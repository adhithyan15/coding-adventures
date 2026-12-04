"""Hybrid 6-Operator FM & Mip-Mapped Wavetable Polyphonic Synthesizer.

Combines ``FmVoice`` and ``WavetableVoiceState`` inside each polyphonic voice
slot with per-voice LFO, master/modulation envelopes, MPE expression routing,
and strictly transactional ``FmWavetableSynth.render_block``.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field

from synth_fm_wavetable.envelope import (
    Lfo,
    LfoConfig,
    OperatorEnvelope,
    OperatorEnvelopeConfig,
)
from synth_fm_wavetable.error import (
    DEFAULT_FRAME_LEN,
    MAX_BLOCK_SAMPLES,
    MAX_MASTER_GAIN,
    MAX_VOICES,
    SynthError,
    flush_denormal,
    midi_note_to_hz,
    safe_tanh,
    validate_block_buffers,
    validate_range,
    validate_sample_rate,
    validate_unit,
)
from synth_fm_wavetable.fm import FmPatchConfig, FmVoice
from synth_fm_wavetable.voice import (
    StealPolicy,
    VoiceAllocator,
    VoiceSlot,
    VoiceState,
)
from synth_fm_wavetable.wavetable import (
    WavetableBank,
    WavetableConfig,
    WavetableVoiceState,
)


@dataclass(slots=True)
class SynthConfig:
    """Top-level synthesizer configuration (SYN02)."""

    max_voices: int = 16
    steal_policy: StealPolicy = StealPolicy.OLDEST
    fm_mix: float = 0.7
    wt_mix: float = 0.5
    master_gain: float = 0.8
    soft_clip: bool = True
    fm_patch: FmPatchConfig = field(default_factory=FmPatchConfig)
    wavetable: WavetableConfig = field(default_factory=WavetableConfig)
    amp_envelope: OperatorEnvelopeConfig = field(
        default_factory=lambda: OperatorEnvelopeConfig.adsr(0.005, 0.2, 0.8, 0.25)
    )
    mod_envelope: OperatorEnvelopeConfig = field(
        default_factory=lambda: OperatorEnvelopeConfig.adsr(0.01, 0.4, 0.2, 0.3)
    )
    lfo: LfoConfig = field(default_factory=LfoConfig)
    lfo_to_pitch_semitones: float = 0.0
    lfo_to_wt_pos: float = 0.0
    lfo_to_fm_index: float = 0.0
    mod_env_to_wt_pos: float = 0.25
    mod_env_to_fm_index: float = 0.0
    cc74_to_wt_pos: float = 0.5
    aftertouch_to_fm_index: float = 0.5

    def validate(self) -> SynthConfig:
        """Validate every synthesizer parameter and nested engine config."""
        if (
            isinstance(self.max_voices, bool)
            or not isinstance(self.max_voices, int)
            or self.max_voices <= 0
            or self.max_voices > MAX_VOICES
        ):
            raise SynthError.invalid_voice_count()
        if not isinstance(self.steal_policy, StealPolicy):
            raise SynthError.invalid_parameter("steal_policy")
        if not isinstance(self.soft_clip, bool):
            raise SynthError.invalid_parameter("soft_clip")
        if not isinstance(self.fm_patch, FmPatchConfig):
            raise SynthError.invalid_parameter("fm_patch")
        if not isinstance(self.wavetable, WavetableConfig):
            raise SynthError.invalid_parameter("wavetable")
        if not isinstance(self.amp_envelope, OperatorEnvelopeConfig):
            raise SynthError.invalid_parameter("amp_envelope")
        if not isinstance(self.mod_envelope, OperatorEnvelopeConfig):
            raise SynthError.invalid_parameter("mod_envelope")
        if not isinstance(self.lfo, LfoConfig):
            raise SynthError.invalid_parameter("lfo")

        return SynthConfig(
            max_voices=self.max_voices,
            steal_policy=self.steal_policy,
            fm_mix=validate_unit("fm_mix", self.fm_mix),
            wt_mix=validate_unit("wt_mix", self.wt_mix),
            master_gain=validate_range(
                "master_gain", self.master_gain, 0.0, MAX_MASTER_GAIN
            ),
            soft_clip=self.soft_clip,
            fm_patch=self.fm_patch.validate(),
            wavetable=self.wavetable.validate(),
            amp_envelope=self.amp_envelope.validate(),
            mod_envelope=self.mod_envelope.validate(),
            lfo=self.lfo.validate(),
            lfo_to_pitch_semitones=validate_range(
                "lfo_to_pitch_semitones", self.lfo_to_pitch_semitones, 0.0, 24.0
            ),
            lfo_to_wt_pos=validate_range(
                "lfo_to_wt_pos", self.lfo_to_wt_pos, -1.0, 1.0
            ),
            lfo_to_fm_index=validate_range(
                "lfo_to_fm_index", self.lfo_to_fm_index, 0.0, 2.0
            ),
            mod_env_to_wt_pos=validate_range(
                "mod_env_to_wt_pos", self.mod_env_to_wt_pos, -1.0, 1.0
            ),
            mod_env_to_fm_index=validate_range(
                "mod_env_to_fm_index", self.mod_env_to_fm_index, 0.0, 2.0
            ),
            cc74_to_wt_pos=validate_range(
                "cc74_to_wt_pos", self.cc74_to_wt_pos, -1.0, 1.0
            ),
            aftertouch_to_fm_index=validate_range(
                "aftertouch_to_fm_index", self.aftertouch_to_fm_index, 0.0, 2.0
            ),
        )


class _SynthVoice:
    """Internal combined FM + Wavetable voice state."""

    __slots__ = ("amp_env", "fm", "lfo", "mod_env", "wt")

    def __init__(self, sample_rate_hz: float, cfg: SynthConfig) -> None:
        self.fm: FmVoice = FmVoice(sample_rate_hz, cfg.fm_patch)
        self.wt: WavetableVoiceState = WavetableVoiceState(sample_rate_hz)
        self.amp_env: OperatorEnvelope = OperatorEnvelope(
            sample_rate_hz, cfg.amp_envelope
        )
        self.mod_env: OperatorEnvelope = OperatorEnvelope(
            sample_rate_hz, cfg.mod_envelope
        )
        self.lfo: Lfo = Lfo(sample_rate_hz, cfg.lfo)

    def clone(self) -> _SynthVoice:
        copy = _SynthVoice.__new__(_SynthVoice)
        copy.fm = self.fm.clone()
        copy.wt = self.wt.clone()
        copy.amp_env = self.amp_env.clone()
        copy.mod_env = self.mod_env.clone()
        copy.lfo = self.lfo.clone()
        return copy

    def copy_from(self, other: _SynthVoice) -> None:
        self.fm.copy_from(other.fm)
        self.wt.copy_from(other.wt)
        self.amp_env.copy_from(other.amp_env)
        self.mod_env.copy_from(other.mod_env)
        self.lfo.copy_from(other.lfo)

    def apply_config(self, sample_rate_hz: float, cfg: SynthConfig) -> None:
        self.fm.apply_patch(sample_rate_hz, cfg.fm_patch)
        self.wt.set_sample_rate(sample_rate_hz)
        self.amp_env.set_sample_rate(sample_rate_hz)
        self.amp_env.set_config(cfg.amp_envelope)
        self.mod_env.set_sample_rate(sample_rate_hz)
        self.mod_env.set_config(cfg.mod_envelope)
        self.lfo.set_config(cfg.lfo)

    def note_on(self, note: int, cfg: SynthConfig) -> None:
        self.fm.note_on(note, cfg.fm_patch)
        self.wt.note_on(cfg.wavetable.unison_voices)
        self.amp_env.set_config(cfg.amp_envelope)
        self.mod_env.set_config(cfg.mod_envelope)
        self.amp_env.trigger(note, 0.0)
        self.mod_env.trigger(note, 0.0)
        self.lfo.trigger()

    def note_off(self) -> None:
        self.fm.note_off()
        self.amp_env.release()
        self.mod_env.release()

    def reset(self) -> None:
        self.fm.reset()
        self.wt.reset()
        self.amp_env.reset()
        self.mod_env.reset()
        self.lfo.trigger()

    def is_active(self) -> bool:
        return self.amp_env.is_active() or self.fm.is_active()


class FmWavetableSynth:
    """Polyphonic 6-Operator FM & Mip-Mapped Wavetable Synthesizer."""

    __slots__ = (
        "_allocator",
        "_bank",
        "_config",
        "_sample_rate_hz",
        "_staging_allocator",
        "_staging_left",
        "_staging_right",
        "_staging_voices",
        "_voices",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        config: SynthConfig,
        bank: WavetableBank | None = None,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, SynthConfig):
            raise SynthError.invalid_parameter("synth_config")
        clean_cfg = config.validate()
        if bank is None:
            resolved_bank = WavetableBank.basic_shapes(DEFAULT_FRAME_LEN)
        else:
            if not isinstance(bank, WavetableBank):
                raise SynthError.invalid_wavetable("expected WavetableBank")
            resolved_bank = bank

        self._sample_rate_hz: float = sr
        self._config: SynthConfig = clean_cfg
        self._bank: WavetableBank = resolved_bank
        self._allocator: VoiceAllocator = VoiceAllocator(
            clean_cfg.max_voices, clean_cfg.steal_policy
        )
        self._staging_allocator: VoiceAllocator = VoiceAllocator(
            clean_cfg.max_voices, clean_cfg.steal_policy
        )
        self._voices: list[_SynthVoice] = [
            _SynthVoice(sr, clean_cfg) for _ in range(clean_cfg.max_voices)
        ]
        self._staging_voices: list[_SynthVoice] = [
            v.clone() for v in self._voices
        ]
        self._staging_left: list[float] = [0.0] * MAX_BLOCK_SAMPLES
        self._staging_right: list[float] = [0.0] * MAX_BLOCK_SAMPLES

    @classmethod
    def with_wavetable(
        cls,
        sample_rate_hz: float,
        config: SynthConfig,
        bank: WavetableBank,
    ) -> FmWavetableSynth:
        """Construct a synth with a custom validated ``WavetableBank``."""
        if not isinstance(bank, WavetableBank):
            raise SynthError.invalid_wavetable("expected WavetableBank")
        return cls(sample_rate_hz, config, bank)

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hz."""
        return self._sample_rate_hz

    def config(self) -> SynthConfig:
        """Return a defensive copy of the active configuration."""
        return self._config.validate()

    def wavetable_bank(self) -> WavetableBank:
        """Access the active wavetable bank."""
        return self._bank

    def set_wavetable_bank(self, bank: WavetableBank) -> None:
        """Replace the active wavetable bank."""
        if not isinstance(bank, WavetableBank):
            raise SynthError.invalid_wavetable("expected WavetableBank")
        self._bank = bank

    def set_config(self, config: SynthConfig) -> None:
        """Update configuration atomically (preserving ``max_voices``)."""
        if not isinstance(config, SynthConfig):
            raise SynthError.invalid_parameter("synth_config")
        clean_cfg = config.validate()
        if clean_cfg.max_voices != self._config.max_voices:
            raise SynthError.invalid_voice_count()
        for v in self._voices:
            v.apply_config(self._sample_rate_hz, clean_cfg)
        self._allocator.set_policy(clean_cfg.steal_policy)
        self._config = clean_cfg

    def voice_slots(self) -> tuple[VoiceSlot, ...]:
        """Read-only view of voice allocator slots."""
        return self._allocator.slots()

    def active_voice_count(self) -> int:
        """Number of currently non-idle voices."""
        return self._allocator.active_count()

    def reset(self) -> None:
        """Reset all voices and MPE channel states."""
        self._allocator.reset()
        for v in self._voices:
            v.reset()

    def note_on(self, channel: int, note: int, velocity: float) -> int:
        """Trigger a MIDI note-on (``ch 0..15``, ``note 0..127``, ``vel [0, 1]``)."""
        outcome = self._allocator.allocate(channel, note, velocity)
        self._voices[outcome.slot].note_on(note, self._config)
        return outcome.slot

    def note_off(self, channel: int, note: int) -> int:
        """Trigger note-off for ``(channel, note)``."""
        released = self._allocator.release_note(channel, note)
        if released > 0:
            for idx, slot in enumerate(self._allocator._internal_slots()):
                if (
                    slot.state == VoiceState.RELEASING
                    and slot.channel == channel
                    and slot.note == note
                ):
                    self._voices[idx].note_off()
        return released

    def set_pitch_bend(self, channel: int, semitones: float) -> None:
        """Set channel pitch bend in semitones (``-96.0..=96.0``)."""
        self._allocator.set_channel_pitch_bend(channel, semitones)

    def set_channel_aftertouch(self, channel: int, value: float) -> None:
        """Set channel aftertouch (``0.0..=1.0``)."""
        self._allocator.set_channel_aftertouch(channel, value)

    def set_note_aftertouch(
        self, channel: int, note: int, value: float
    ) -> None:
        """Set polyphonic key aftertouch (``0.0..=1.0``) for ``(channel, note)``."""
        self._allocator.set_note_aftertouch(channel, note, value)

    def set_cc74(self, channel: int, value: float) -> None:
        """Set channel CC74 brightness / morph (``0.0..=1.0``)."""
        self._allocator.set_channel_cc74(channel, value)

    def render_block(self, left: list[float], right: list[float]) -> None:
        """Render a stereo audio block (``1..=4096``) transactionally."""
        n = validate_block_buffers(left, right)

        self._staging_allocator.copy_from_existing(self._allocator)
        for dst_v, src_v in zip(self._staging_voices, self._voices, strict=True):
            dst_v.copy_from(src_v)

        cfg = self._config
        bank = self._bank
        max_v = self._staging_allocator.max_voices()
        staging_slots = self._staging_allocator._internal_slots()
        staging_voices = self._staging_voices
        fm_mix = cfg.fm_mix
        wt_mix = cfg.wt_mix
        mix_sum = fm_mix + wt_mix

        for i in range(n):
            mix_l = 0.0
            mix_r = 0.0

            for slot_idx in range(max_v):
                slot = staging_slots[slot_idx]
                if slot.state == VoiceState.IDLE:
                    continue

                voice = staging_voices[slot_idx]
                amp_env_val = voice.amp_env.next_sample()
                mod_env_val = voice.mod_env.next_sample()
                lfo_val = voice.lfo.next_sample()

                total_bend = (
                    slot.pitch_bend_semitones
                    + lfo_val * cfg.lfo_to_pitch_semitones
                )
                note_hz = midi_note_to_hz(slot.note, total_bend)

                wt_pos_offset = (
                    lfo_val * cfg.lfo_to_wt_pos
                    + mod_env_val * cfg.mod_env_to_wt_pos
                    + (slot.cc74 - 0.5) * 2.0 * cfg.cc74_to_wt_pos
                )

                raw_fm_scale = (
                    1.0
                    + lfo_val * cfg.lfo_to_fm_index
                    + mod_env_val * cfg.mod_env_to_fm_index
                    + slot.aftertouch * cfg.aftertouch_to_fm_index
                )
                fm_mod_scale = max(0.0, min(4.0, raw_fm_scale))

                if fm_mix > 0.0:
                    fm_sample = voice.fm.process_sample(
                        note_hz, slot.velocity, fm_mod_scale, cfg.fm_patch
                    )
                else:
                    fm_sample = 0.0

                if wt_mix > 0.0:
                    wt_l, wt_r = voice.wt.process_sample(
                        bank, cfg.wavetable, note_hz, wt_pos_offset
                    )
                else:
                    wt_l, wt_r = 0.0, 0.0

                wt_amp = amp_env_val * slot.velocity
                voice_l = fm_mix * fm_sample + wt_mix * wt_l * wt_amp
                voice_r = fm_mix * fm_sample + wt_mix * wt_r * wt_amp
                if not math.isfinite(voice_l) or not math.isfinite(voice_r):
                    raise SynthError.non_finite_output()

                mix_l += voice_l
                mix_r += voice_r
                if not math.isfinite(mix_l) or not math.isfinite(mix_r):
                    raise SynthError.non_finite_output()

                fm_env_lvl = (
                    voice.fm.carrier_envelope_level(cfg.fm_patch) * slot.velocity
                    if fm_mix > 0.0
                    else 0.0
                )
                if mix_sum > 0.0:
                    combined_level = max(
                        0.0,
                        min(
                            1.0,
                            (fm_mix * fm_env_lvl + wt_mix * wt_amp) / mix_sum,
                        ),
                    )
                else:
                    combined_level = 0.0
                self._staging_allocator.set_amp_level(slot_idx, combined_level)

                still_active = (
                    wt_mix > 0.0 and voice.amp_env.is_active()
                ) or (fm_mix > 0.0 and voice.fm.is_active())
                if (
                    slot.state == VoiceState.RELEASING and not still_active
                ) or not voice.is_active():
                    self._staging_allocator.mark_idle(slot_idx)
                    voice.reset()

            pre_master_l = mix_l * cfg.master_gain
            pre_master_r = mix_r * cfg.master_gain
            if not math.isfinite(pre_master_l) or not math.isfinite(pre_master_r):
                raise SynthError.non_finite_output()

            if cfg.soft_clip:
                out_l = safe_tanh(pre_master_l)
                out_r = safe_tanh(pre_master_r)
            else:
                out_l = flush_denormal(pre_master_l)
                out_r = flush_denormal(pre_master_r)

            if not math.isfinite(out_l) or not math.isfinite(out_r):
                raise SynthError.non_finite_output()

            self._staging_left[i] = out_l
            self._staging_right[i] = out_r

        left[:] = self._staging_left[:n]
        right[:] = self._staging_right[:n]
        self._allocator.copy_from_existing(self._staging_allocator)
        for dst_v, src_v in zip(self._voices, self._staging_voices, strict=True):
            dst_v.copy_from(src_v)
