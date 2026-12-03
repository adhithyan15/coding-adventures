"""Polyphonic subtractive synthesizer engine (`SYN01`)."""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from enum import Enum

from synth_subtractive.envelope import AdsrConfig, AdsrEnvelope, Lfo, LfoConfig
from synth_subtractive.error import (
    FILTER_NYQUIST_RATIO,
    MAX_DETUNE_CENTS,
    MAX_DUTY_CYCLE,
    MAX_ENV_DEPTH_OCTAVES,
    MAX_FILTER_DRIVE,
    MAX_LADDER_RESONANCE,
    MAX_MASTER_GAIN,
    MAX_OSC_DETUNE_SEMITONES,
    MAX_SVF_RESONANCE,
    MIN_CUTOFF_HZ,
    MIN_DUTY_CYCLE,
    MIN_FILTER_DRIVE,
    U64_MASK,
    SynthError,
    flush_denormal,
    midi_note_to_hz,
    validate_filter_cutoff,
    validate_midi_channel,
    validate_midi_note,
    validate_mutable_stereo_lists,
    validate_range,
    validate_sample_rate,
    validate_u64,
    validate_unison,
    validate_unit,
    validate_voices,
)
from synth_subtractive.filter import (
    FilterMode,
    LadderFilter,
    LadderFilterConfig,
    ZdfSvfConfig,
    ZdfSvfFilter,
)
from synth_subtractive.oscillator import (
    OscWaveform,
    PolyBlepOscConfig,
    PolyBlepOscillator,
)
from synth_subtractive.voice import StealPolicy, VoiceAllocator, VoiceSlot


class FilterKind(Enum):
    """Selects which resonant filter topology processes each voice."""

    ZDF_SVF = "ZdfSvf"
    LADDER = "Ladder"


@dataclass
class SubtractiveSynthConfig:
    """Complete patch and engine configuration for ``SubtractiveSynth``."""

    max_voices: int = 16
    steal_policy: StealPolicy = StealPolicy.OLDEST
    osc1_waveform: OscWaveform = OscWaveform.SAW
    osc1_duty_cycle: float = 0.5
    osc1_level: float = 0.8
    osc2_waveform: OscWaveform = OscWaveform.SQUARE
    osc2_duty_cycle: float = 0.5
    osc2_detune_semitones: float = 0.0
    osc2_level: float = 0.4
    unison_voices: int = 1
    unison_detune_cents: float = 10.0
    unison_stereo_spread: float = 0.5
    filter_kind: FilterKind = FilterKind.LADDER
    filter_mode: FilterMode = FilterMode.LOWPASS
    filter_cutoff_hz: float = 2_000.0
    filter_resonance: float = 0.25
    filter_drive: float = 1.0
    filter_env_depth_octaves: float = 2.0
    filter_key_track: float = 0.0
    amp_adsr: AdsrConfig = field(default_factory=AdsrConfig)
    filter_adsr: AdsrConfig = field(default_factory=AdsrConfig)
    lfo_config: LfoConfig = field(default_factory=LfoConfig)
    lfo_pitch_depth_semitones: float = 0.0
    lfo_cutoff_depth_octaves: float = 0.0
    lfo_pwm_depth: float = 0.0
    cc74_cutoff_octaves: float = 2.0
    aftertouch_cutoff_octaves: float = 1.5
    aftertouch_lfo_depth: float = 0.0
    master_gain: float = 0.5
    seed: int = 0x5359_4E30_3100_0001


def _validate_synth_config(config: object, sr: float) -> SubtractiveSynthConfig:
    if not isinstance(config, SubtractiveSynthConfig):
        raise SynthError.out_of_range("config", "expected SubtractiveSynthConfig")
    if not isinstance(config.steal_policy, StealPolicy):
        raise SynthError.out_of_range("steal_policy", "expected StealPolicy")
    if not isinstance(config.osc1_waveform, OscWaveform):
        raise SynthError.out_of_range("osc1_waveform", "expected OscWaveform")
    if not isinstance(config.osc2_waveform, OscWaveform):
        raise SynthError.out_of_range("osc2_waveform", "expected OscWaveform")
    if not isinstance(config.filter_kind, FilterKind):
        raise SynthError.out_of_range("filter_kind", "expected FilterKind")
    if not isinstance(config.filter_mode, FilterMode):
        raise SynthError.out_of_range("filter_mode", "expected FilterMode")

    max_voices = validate_voices(config.max_voices)
    o1_duty = validate_range(
        "osc1_duty_cycle", config.osc1_duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE
    )
    o1_lvl = validate_unit("osc1_level", config.osc1_level)
    o2_duty = validate_range(
        "osc2_duty_cycle", config.osc2_duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE
    )
    o2_det = validate_range(
        "osc2_detune_semitones",
        config.osc2_detune_semitones,
        -MAX_OSC_DETUNE_SEMITONES,
        MAX_OSC_DETUNE_SEMITONES,
    )
    o2_lvl = validate_unit("osc2_level", config.osc2_level)
    unison = validate_unison(config.unison_voices)
    u_det = validate_range(
        "unison_detune_cents", config.unison_detune_cents, 0.0, MAX_DETUNE_CENTS
    )
    u_spr = validate_unit("unison_stereo_spread", config.unison_stereo_spread)
    fc = validate_filter_cutoff(config.filter_cutoff_hz, sr)
    max_res = (
        MAX_SVF_RESONANCE
        if config.filter_kind is FilterKind.ZDF_SVF
        else MAX_LADDER_RESONANCE
    )
    res = validate_range("filter_resonance", config.filter_resonance, 0.0, max_res)
    drv = validate_range(
        "filter_drive", config.filter_drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE
    )
    env_depth = validate_range(
        "filter_env_depth_octaves",
        config.filter_env_depth_octaves,
        -MAX_ENV_DEPTH_OCTAVES,
        MAX_ENV_DEPTH_OCTAVES,
    )
    key_track = validate_unit("filter_key_track", config.filter_key_track)
    lfo_pitch = validate_range(
        "lfo_pitch_depth_semitones",
        config.lfo_pitch_depth_semitones,
        -MAX_OSC_DETUNE_SEMITONES,
        MAX_OSC_DETUNE_SEMITONES,
    )
    lfo_cut = validate_range(
        "lfo_cutoff_depth_octaves",
        config.lfo_cutoff_depth_octaves,
        -MAX_ENV_DEPTH_OCTAVES,
        MAX_ENV_DEPTH_OCTAVES,
    )
    lfo_pwm = validate_range("lfo_pwm_depth", config.lfo_pwm_depth, 0.0, 0.45)
    cc74_oct = validate_range(
        "cc74_cutoff_octaves",
        config.cc74_cutoff_octaves,
        -MAX_ENV_DEPTH_OCTAVES,
        MAX_ENV_DEPTH_OCTAVES,
    )
    at_oct = validate_range(
        "aftertouch_cutoff_octaves",
        config.aftertouch_cutoff_octaves,
        -MAX_ENV_DEPTH_OCTAVES,
        MAX_ENV_DEPTH_OCTAVES,
    )
    at_lfo = validate_unit("aftertouch_lfo_depth", config.aftertouch_lfo_depth)
    master_gain = validate_range(
        "master_gain", config.master_gain, 0.0, MAX_MASTER_GAIN
    )
    seed = validate_u64("seed", config.seed)

    # Validate nested configs early and defensively copy them.
    if not isinstance(config.amp_adsr, AdsrConfig):
        raise SynthError.out_of_range("amp_adsr", "expected AdsrConfig")
    if not isinstance(config.filter_adsr, AdsrConfig):
        raise SynthError.out_of_range("filter_adsr", "expected AdsrConfig")
    if not isinstance(config.lfo_config, LfoConfig):
        raise SynthError.out_of_range("lfo_config", "expected LfoConfig")
    amp_adsr = AdsrEnvelope(sr, config.amp_adsr)._config
    filter_adsr = AdsrEnvelope(sr, config.filter_adsr)._config
    lfo_cfg = Lfo(sr, config.lfo_config)._config

    return SubtractiveSynthConfig(
        max_voices=max_voices,
        steal_policy=config.steal_policy,
        osc1_waveform=config.osc1_waveform,
        osc1_duty_cycle=o1_duty,
        osc1_level=o1_lvl,
        osc2_waveform=config.osc2_waveform,
        osc2_duty_cycle=o2_duty,
        osc2_detune_semitones=o2_det,
        osc2_level=o2_lvl,
        unison_voices=unison,
        unison_detune_cents=u_det,
        unison_stereo_spread=u_spr,
        filter_kind=config.filter_kind,
        filter_mode=config.filter_mode,
        filter_cutoff_hz=fc,
        filter_resonance=res,
        filter_drive=drv,
        filter_env_depth_octaves=env_depth,
        filter_key_track=key_track,
        amp_adsr=amp_adsr,
        filter_adsr=filter_adsr,
        lfo_config=lfo_cfg,
        lfo_pitch_depth_semitones=lfo_pitch,
        lfo_cutoff_depth_octaves=lfo_cut,
        lfo_pwm_depth=lfo_pwm,
        cc74_cutoff_octaves=cc74_oct,
        aftertouch_cutoff_octaves=at_oct,
        aftertouch_lfo_depth=at_lfo,
        master_gain=master_gain,
        seed=seed,
    )


class _SynthVoice:
    __slots__ = (
        "amp_env",
        "filter_env",
        "ladder_l",
        "ladder_r",
        "lfo",
        "osc1",
        "osc2",
        "svf_l",
        "svf_r",
    )

    def __init__(
        self, sr: float, cfg: SubtractiveSynthConfig, slot_idx: int
    ) -> None:
        step = (slot_idx * 0x9E37_79B9_7F4A_7C15) & U64_MASK
        voice_seed = (cfg.seed + step) & U64_MASK
        base_f = min(440.0, 0.45 * sr)
        self.osc1 = PolyBlepOscillator(
            sr,
            PolyBlepOscConfig(
                waveform=cfg.osc1_waveform,
                freq_hz=base_f,
                duty_cycle=cfg.osc1_duty_cycle,
                unison_voices=cfg.unison_voices,
                detune_cents=cfg.unison_detune_cents,
                stereo_spread=cfg.unison_stereo_spread,
                seed=voice_seed,
            ),
        )
        self.osc2 = PolyBlepOscillator(
            sr,
            PolyBlepOscConfig(
                waveform=cfg.osc2_waveform,
                freq_hz=base_f,
                duty_cycle=cfg.osc2_duty_cycle,
                unison_voices=cfg.unison_voices,
                detune_cents=cfg.unison_detune_cents,
                stereo_spread=cfg.unison_stereo_spread,
                seed=voice_seed ^ 0xA5A5_5A5A_1234_5678,
            ),
        )
        svf_res = min(cfg.filter_resonance, MAX_SVF_RESONANCE)
        ladder_res = min(cfg.filter_resonance, MAX_LADDER_RESONANCE)
        svf_cfg = ZdfSvfConfig(
            mode=cfg.filter_mode,
            cutoff_hz=cfg.filter_cutoff_hz,
            resonance=svf_res,
            drive=cfg.filter_drive,
        )
        ladder_cfg = LadderFilterConfig(
            mode=cfg.filter_mode,
            cutoff_hz=cfg.filter_cutoff_hz,
            resonance=ladder_res,
            drive=cfg.filter_drive,
        )
        self.svf_l = ZdfSvfFilter(sr, svf_cfg)
        self.svf_r = ZdfSvfFilter(sr, svf_cfg)
        self.ladder_l = LadderFilter(sr, ladder_cfg)
        self.ladder_r = LadderFilter(sr, ladder_cfg)
        self.amp_env = AdsrEnvelope(sr, cfg.amp_adsr)
        self.filter_env = AdsrEnvelope(sr, cfg.filter_adsr)
        lfo_cfg = LfoConfig(
            waveform=cfg.lfo_config.waveform,
            rate_hz=cfg.lfo_config.rate_hz,
            bipolar=cfg.lfo_config.bipolar,
            seed=voice_seed ^ 0x4C46_4F00_0000_0001,
        )
        self.lfo = Lfo(sr, lfo_cfg)

    def clone(self) -> _SynthVoice:
        copy = _SynthVoice.__new__(_SynthVoice)
        copy.osc1 = self.osc1.clone()
        copy.osc2 = self.osc2.clone()
        copy.svf_l = self.svf_l.clone()
        copy.svf_r = self.svf_r.clone()
        copy.ladder_l = self.ladder_l.clone()
        copy.ladder_r = self.ladder_r.clone()
        copy.amp_env = self.amp_env.clone()
        copy.filter_env = self.filter_env.clone()
        copy.lfo = self.lfo.clone()
        return copy

    def trigger(self, was_stolen: bool) -> None:
        if not was_stolen:
            self.osc1.reset()
            self.osc2.reset()
            self.svf_l.reset()
            self.svf_r.reset()
            self.ladder_l.reset()
            self.ladder_r.reset()
            self.lfo.reset()
        self.amp_env.trigger(not was_stolen)
        self.filter_env.trigger(not was_stolen)

    def release(self) -> None:
        self.amp_env.release()
        self.filter_env.release()

    def reset(self) -> None:
        self.osc1.reset()
        self.osc2.reset()
        self.svf_l.reset()
        self.svf_r.reset()
        self.ladder_l.reset()
        self.ladder_r.reset()
        self.amp_env.reset()
        self.filter_env.reset()
        self.lfo.reset()


class SubtractiveSynth:
    """Deterministic polyphonic subtractive synthesizer (``SYN01``)."""

    __slots__ = ("_allocator", "_config", "_sample_rate_hz", "_voices")

    def __init__(self, sample_rate_hz: float, config: SubtractiveSynthConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        cfg = _validate_synth_config(config, sr)
        self._sample_rate_hz: float = sr
        self._config: SubtractiveSynthConfig = cfg
        self._allocator: VoiceAllocator = VoiceAllocator(
            cfg.max_voices, cfg.steal_policy
        )
        self._voices: list[_SynthVoice] = [
            _SynthVoice(sr, cfg, idx) for idx in range(cfg.max_voices)
        ]

    def sample_rate_hz(self) -> float:
        """Return the configured sample rate in Hertz."""
        return self._sample_rate_hz

    def config(self) -> SubtractiveSynthConfig:
        """Return a defensive copy of the synth configuration."""
        c = self._config
        return SubtractiveSynthConfig(
            max_voices=c.max_voices,
            steal_policy=c.steal_policy,
            osc1_waveform=c.osc1_waveform,
            osc1_duty_cycle=c.osc1_duty_cycle,
            osc1_level=c.osc1_level,
            osc2_waveform=c.osc2_waveform,
            osc2_duty_cycle=c.osc2_duty_cycle,
            osc2_detune_semitones=c.osc2_detune_semitones,
            osc2_level=c.osc2_level,
            unison_voices=c.unison_voices,
            unison_detune_cents=c.unison_detune_cents,
            unison_stereo_spread=c.unison_stereo_spread,
            filter_kind=c.filter_kind,
            filter_mode=c.filter_mode,
            filter_cutoff_hz=c.filter_cutoff_hz,
            filter_resonance=c.filter_resonance,
            filter_drive=c.filter_drive,
            filter_env_depth_octaves=c.filter_env_depth_octaves,
            filter_key_track=c.filter_key_track,
            amp_adsr=AdsrConfig(
                attack_seconds=c.amp_adsr.attack_seconds,
                decay_seconds=c.amp_adsr.decay_seconds,
                sustain_level=c.amp_adsr.sustain_level,
                release_seconds=c.amp_adsr.release_seconds,
            ),
            filter_adsr=AdsrConfig(
                attack_seconds=c.filter_adsr.attack_seconds,
                decay_seconds=c.filter_adsr.decay_seconds,
                sustain_level=c.filter_adsr.sustain_level,
                release_seconds=c.filter_adsr.release_seconds,
            ),
            lfo_config=LfoConfig(
                waveform=c.lfo_config.waveform,
                rate_hz=c.lfo_config.rate_hz,
                bipolar=c.lfo_config.bipolar,
                seed=c.lfo_config.seed,
            ),
            lfo_pitch_depth_semitones=c.lfo_pitch_depth_semitones,
            lfo_cutoff_depth_octaves=c.lfo_cutoff_depth_octaves,
            lfo_pwm_depth=c.lfo_pwm_depth,
            cc74_cutoff_octaves=c.cc74_cutoff_octaves,
            aftertouch_cutoff_octaves=c.aftertouch_cutoff_octaves,
            aftertouch_lfo_depth=c.aftertouch_lfo_depth,
            master_gain=c.master_gain,
            seed=c.seed,
        )

    def active_voices(self) -> int:
        """Return the current number of active sounding voices."""
        return self._allocator.active_count()

    def voice_slots(self) -> list[VoiceSlot]:
        """Return defensive copies of all voice allocation slots."""
        return self._allocator.slots()

    def reset(self) -> None:
        """Reset all voices, filters, envelopes, and MPE per-channel state."""
        self._allocator.reset()
        for v in self._voices:
            v.reset()

    def note_on(self, channel: int, note: int, velocity: float) -> None:
        """Trigger a polyphonic note (``velocity == 0.0`` triggers ``note_off``)."""
        ch = validate_midi_channel(channel)
        n = validate_midi_note(note)
        vel = validate_unit("velocity", velocity)
        if vel == 0.0:
            self.note_off(ch, n)
            return
        slot_idx, was_stolen = self._allocator.allocate(ch, n, vel)
        self._voices[slot_idx].trigger(was_stolen)
        self._allocator.set_amp_level(
            slot_idx, self._voices[slot_idx].amp_env.level()
        )

    def note_off(self, channel: int, note: int) -> None:
        """Release any held voices matching ``(channel, note)``."""
        released = self._allocator.release(channel, note)
        for idx in released:
            self._voices[idx].release()

    def all_notes_off(self) -> None:
        """Release all held voices into their envelope release stage."""
        for idx in self._allocator.release_all():
            self._voices[idx].release()

    def set_pitch_bend(self, channel: int, semitones: float) -> None:
        """Set MPE per-channel pitch bend (``-96.0..=96.0`` semitones)."""
        self._allocator.set_channel_pitch_bend(channel, semitones)

    def set_aftertouch(self, channel: int, value: float) -> None:
        """Set per-channel aftertouch (``0.0..=1.0``)."""
        self._allocator.set_channel_aftertouch(channel, value)

    def set_note_aftertouch(self, channel: int, note: int, value: float) -> None:
        """Set polyphonic key aftertouch (``0.0..=1.0``) for ``(channel, note)``."""
        self._allocator.set_note_aftertouch(channel, note, value)

    def set_cc74(self, channel: int, value: float) -> None:
        """Set MPE CC#74 timbre/slide (``0.0..=1.0``) for ``channel``."""
        self._allocator.set_channel_cc74(channel, value)

    def render_block(self, left: object, right: object) -> None:
        """Render stereo frames into distinct ``left`` and ``right`` lists."""
        frames = validate_mutable_stereo_lists(left, right)
        if frames == 0:
            return

        staged_alloc = self._allocator.clone()
        staged_voices = [v.clone() for v in self._voices]
        out_l: list[float] = []
        out_r: list[float] = []

        sr = self._sample_rate_hz
        max_cutoff = max(MIN_CUTOFF_HZ, FILTER_NYQUIST_RATIO * sr)
        cfg = self._config
        max_voices = cfg.max_voices

        for _ in range(frames):
            mix_l = 0.0
            mix_r = 0.0

            for slot_idx in range(max_voices):
                slot = staged_alloc._slots[slot_idx]
                if not slot.active:
                    continue

                voice = staged_voices[slot_idx]
                amp_val = voice.amp_env.next_sample()
                if voice.amp_env.is_idle():
                    staged_alloc.mark_idle(slot_idx)
                    continue
                staged_alloc.set_amp_level(slot_idx, amp_val)

                filt_env_val = voice.filter_env.next_sample()
                lfo_val = voice.lfo.next_sample()
                lfo_depth_scale = 1.0 + slot.aftertouch * cfg.aftertouch_lfo_depth

                pitch_mod_semi = (
                    slot.pitch_bend_semitones
                    + lfo_val * cfg.lfo_pitch_depth_semitones * lfo_depth_scale
                )
                f1 = midi_note_to_hz(slot.note, pitch_mod_semi, sr)
                f2 = midi_note_to_hz(
                    slot.note, pitch_mod_semi + cfg.osc2_detune_semitones, sr
                )

                duty1 = max(
                    MIN_DUTY_CYCLE,
                    min(
                        MAX_DUTY_CYCLE,
                        cfg.osc1_duty_cycle + lfo_val * cfg.lfo_pwm_depth,
                    ),
                )
                duty2 = max(
                    MIN_DUTY_CYCLE,
                    min(
                        MAX_DUTY_CYCLE,
                        cfg.osc2_duty_cycle + lfo_val * cfg.lfo_pwm_depth,
                    ),
                )

                o1_l, o1_r = voice.osc1.render_frame_modulated(f1, duty1)
                o2_l, o2_r = voice.osc2.render_frame_modulated(f2, duty2)

                osc_l = cfg.osc1_level * o1_l + cfg.osc2_level * o2_l
                osc_r = cfg.osc1_level * o1_r + cfg.osc2_level * o2_r

                octaves = (
                    filt_env_val * cfg.filter_env_depth_octaves
                    + slot.cc74 * cfg.cc74_cutoff_octaves
                    + slot.aftertouch * cfg.aftertouch_cutoff_octaves
                    + lfo_val * cfg.lfo_cutoff_depth_octaves * lfo_depth_scale
                    + cfg.filter_key_track * ((float(slot.note) - 60.0) / 12.0)
                )
                if math.isfinite(octaves):
                    clamped_oct = max(-16.0, min(16.0, octaves))
                    eff_cutoff = max(
                        MIN_CUTOFF_HZ,
                        min(max_cutoff, cfg.filter_cutoff_hz * (2.0**clamped_oct)),
                    )
                else:
                    eff_cutoff = cfg.filter_cutoff_hz

                if cfg.filter_kind is FilterKind.ZDF_SVF:
                    voice.svf_l.set_cutoff_clamped(eff_cutoff)
                    voice.svf_r.set_cutoff_clamped(eff_cutoff)
                    flt_l = voice.svf_l.process_sample(osc_l)
                    flt_r = voice.svf_r.process_sample(osc_r)
                else:
                    voice.ladder_l.set_cutoff_clamped(eff_cutoff)
                    voice.ladder_r.set_cutoff_clamped(eff_cutoff)
                    flt_l = voice.ladder_l.process_sample(osc_l)
                    flt_r = voice.ladder_r.process_sample(osc_r)

                voice_gain = amp_val * slot.velocity
                mix_l += flt_l * voice_gain
                mix_r += flt_r * voice_gain

            out_l.append(flush_denormal(mix_l * cfg.master_gain))
            out_r.append(flush_denormal(mix_r * cfg.master_gain))

        self._allocator = staged_alloc
        self._voices = staged_voices
        assert isinstance(left, list) and isinstance(right, list)
        left[:] = out_l
        right[:] = out_r
