"""5-stage DX-style / ADSR operator envelopes and per-voice LFO.

All stage durations are converted to per-sample increments with an explicit
``effective_samples <= 1.0 -> step = 1.0`` guard so ultra-short non-zero times
(such as ``1e-309 s``) never overflow ``1.0 / (t * sr)`` to ``+Inf`` and
collapse via ``flush_coeff`` into a permanent ``0.0`` envelope lockup.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum

from synth_fm_wavetable.error import (
    MAX_ENV_SECONDS,
    MAX_LFO_HZ,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    SynthError,
    convex_mix,
    flush_coeff,
    flush_denormal,
    safe_finite_float,
    validate_range,
    validate_sample_rate,
    validate_unit,
    wrap_phase,
)

_TAU: float = math.tau


class EnvelopeStage(Enum):
    """Stages of the 5-stage DX-style / ADSR operator envelope."""

    IDLE = "Idle"
    DELAY = "Delay"
    ATTACK = "Attack"
    DECAY1 = "Decay1"
    DECAY2 = "Decay2"
    SUSTAIN = "Sustain"
    RELEASE = "Release"


@dataclass(slots=True)
class OperatorEnvelopeConfig:
    """Configuration for a 5-stage operator envelope (or classic 4-stage ADSR)."""

    delay_seconds: float = 0.0
    attack_seconds: float = 0.005
    decay1_seconds: float = 0.25
    break_level: float = 0.7
    decay2_seconds: float = 0.0
    sustain_level: float = 0.7
    release_seconds: float = 0.2

    @classmethod
    def adsr(
        cls,
        attack_seconds: float,
        decay_seconds: float,
        sustain_level: float,
        release_seconds: float,
    ) -> OperatorEnvelopeConfig:
        """Construct a standard 4-stage ADSR envelope configuration."""
        return cls(
            delay_seconds=0.0,
            attack_seconds=attack_seconds,
            decay1_seconds=decay_seconds,
            break_level=sustain_level,
            decay2_seconds=0.0,
            sustain_level=sustain_level,
            release_seconds=release_seconds,
        )

    def validate(self) -> OperatorEnvelopeConfig:
        """Validate all envelope durations and levels, returning a clean copy."""
        return OperatorEnvelopeConfig(
            delay_seconds=validate_range(
                "delay_seconds", self.delay_seconds, 0.0, MAX_ENV_SECONDS
            ),
            attack_seconds=validate_range(
                "attack_seconds", self.attack_seconds, 0.0, MAX_ENV_SECONDS
            ),
            decay1_seconds=validate_range(
                "decay1_seconds", self.decay1_seconds, 0.0, MAX_ENV_SECONDS
            ),
            break_level=validate_unit("break_level", self.break_level),
            decay2_seconds=validate_range(
                "decay2_seconds", self.decay2_seconds, 0.0, MAX_ENV_SECONDS
            ),
            sustain_level=validate_unit("sustain_level", self.sustain_level),
            release_seconds=validate_range(
                "release_seconds", self.release_seconds, 0.0, MAX_ENV_SECONDS
            ),
        )


class OperatorEnvelope:
    """Real-time-safe 5-stage / ADSR operator envelope state machine."""

    __slots__ = (
        "_attack_inc",
        "_config",
        "_decay1_inc",
        "_decay2_inc",
        "_delay_remaining",
        "_level",
        "_rate_scale",
        "_release_inc",
        "_sample_rate_hz",
        "_stage",
        "_stage_pos",
        "_stage_start_level",
    )

    def __init__(
        self, sample_rate_hz: float, config: OperatorEnvelopeConfig
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, OperatorEnvelopeConfig):
            raise SynthError.invalid_parameter("envelope_config")
        clean_cfg = config.validate()
        self._config: OperatorEnvelopeConfig = clean_cfg
        self._sample_rate_hz: float = sr
        self._rate_scale: float = 1.0
        self._stage: EnvelopeStage = EnvelopeStage.IDLE
        self._level: float = 0.0
        self._stage_pos: float = 0.0
        self._stage_start_level: float = 0.0
        self._delay_remaining: int = 0
        self._attack_inc: float = 1.0
        self._decay1_inc: float = 1.0
        self._decay2_inc: float = 1.0
        self._release_inc: float = 1.0
        self._recompute_steps()

    @staticmethod
    def _compute_inc(duration_seconds: float, sr: float, rate_scale: float) -> float:
        samples = (duration_seconds / rate_scale) * sr
        if not math.isfinite(samples) or samples <= 1.0:
            return 1.0
        inc = flush_coeff(1.0 / samples)
        return SUBNORMAL_THRESHOLD if inc < SUBNORMAL_THRESHOLD else inc

    def _recompute_steps(self) -> None:
        sr = self._sample_rate_hz
        rs = self._rate_scale
        self._attack_inc = self._compute_inc(self._config.attack_seconds, sr, rs)
        self._decay1_inc = self._compute_inc(self._config.decay1_seconds, sr, rs)
        self._decay2_inc = self._compute_inc(self._config.decay2_seconds, sr, rs)
        self._release_inc = self._compute_inc(self._config.release_seconds, sr, rs)

    def clone(self) -> OperatorEnvelope:
        """Create an independent deep copy for transactional staging."""
        copy = OperatorEnvelope.__new__(OperatorEnvelope)
        copy._config = self._config.validate()
        copy._sample_rate_hz = self._sample_rate_hz
        copy._rate_scale = self._rate_scale
        copy._stage = self._stage
        copy._level = self._level
        copy._stage_pos = self._stage_pos
        copy._stage_start_level = self._stage_start_level
        copy._delay_remaining = self._delay_remaining
        copy._attack_inc = self._attack_inc
        copy._decay1_inc = self._decay1_inc
        copy._decay2_inc = self._decay2_inc
        copy._release_inc = self._release_inc
        return copy

    def copy_from(self, other: OperatorEnvelope) -> None:
        """Copy state from ``other`` into ``self``."""
        if not isinstance(other, OperatorEnvelope):
            raise SynthError.invalid_parameter("operator_envelope")
        self._config = other._config
        self._sample_rate_hz = other._sample_rate_hz
        self._rate_scale = other._rate_scale
        self._stage = other._stage
        self._level = other._level
        self._stage_pos = other._stage_pos
        self._stage_start_level = other._stage_start_level
        self._delay_remaining = other._delay_remaining
        self._attack_inc = other._attack_inc
        self._decay1_inc = other._decay1_inc
        self._decay2_inc = other._decay2_inc
        self._release_inc = other._release_inc

    def set_config(self, config: OperatorEnvelopeConfig) -> None:
        """Update configuration without losing sample rate (validates first)."""
        if not isinstance(config, OperatorEnvelopeConfig):
            raise SynthError.invalid_parameter("envelope_config")
        self._config = config.validate()
        self._recompute_steps()

    def set_sample_rate(self, sample_rate_hz: float) -> None:
        """Update sample rate (validates first)."""
        self._sample_rate_hz = validate_sample_rate(sample_rate_hz)
        self._recompute_steps()

    def trigger(self, midi_note: int, key_rate_scaling: float) -> None:
        """Trigger note-on with optional key-rate scaling (``[0.0, 1.0]``)."""
        if isinstance(midi_note, bool) or not isinstance(midi_note, int):
            note = 60
        else:
            note = 0 if midi_note < 0 else (127 if midi_note > 127 else midi_note)

        fk = safe_finite_float(key_rate_scaling)
        krs = 0.0 if fk is None else max(0.0, min(1.0, fk))

        note_offset = float(note) - 60.0
        raw_scale = 2.0 ** (krs * note_offset / 24.0)
        self._rate_scale = max(0.125, min(8.0, raw_scale))
        self._recompute_steps()

        self._stage_pos = 0.0
        self._stage_start_level = 0.0
        self._level = 0.0
        delay_samples = (
            self._config.delay_seconds / self._rate_scale
        ) * self._sample_rate_hz
        if math.isfinite(delay_samples) and delay_samples > 1.0:
            rounded = round(delay_samples)
            self._delay_remaining = min(U64_MAX, max(0, int(rounded)))
            self._stage = EnvelopeStage.DELAY
        else:
            self._delay_remaining = 0
            self._stage = EnvelopeStage.ATTACK

    def release(self) -> None:
        """Trigger release phase from the current level."""
        if self._stage == EnvelopeStage.IDLE:
            return
        self._release_inc = self._compute_inc(
            self._config.release_seconds, self._sample_rate_hz, self._rate_scale
        )
        if self._level <= 0.0 or self._release_inc >= 1.0:
            self._level = 0.0
            self._stage_pos = 0.0
            self._stage_start_level = 0.0
            self._stage = EnvelopeStage.IDLE
        else:
            self._stage_start_level = self._level
            self._stage_pos = 0.0
            self._stage = EnvelopeStage.RELEASE

    def reset(self) -> None:
        """Reset envelope immediately to idle ``0.0``."""
        self._stage = EnvelopeStage.IDLE
        self._level = 0.0
        self._stage_pos = 0.0
        self._stage_start_level = 0.0
        self._delay_remaining = 0

    def stage(self) -> EnvelopeStage:
        """Current envelope stage."""
        return self._stage

    def current_level(self) -> float:
        """Current envelope level in ``[0.0, 1.0]``."""
        return self._level

    def is_active(self) -> bool:
        """Whether the envelope is still producing non-idle output."""
        return self._stage != EnvelopeStage.IDLE

    def _advance_from_attack(self) -> None:
        self._stage_pos = 0.0
        self._stage_start_level = 1.0
        if self._decay1_inc >= 1.0:
            self._advance_from_decay1()
        else:
            self._stage = EnvelopeStage.DECAY1

    def _advance_from_decay1(self) -> None:
        self._stage_pos = 0.0
        self._stage_start_level = self._config.break_level
        if self._decay2_inc >= 1.0:
            self._stage = EnvelopeStage.SUSTAIN
        else:
            self._stage = EnvelopeStage.DECAY2

    def next_sample(self) -> float:
        """Advance one sample and return the flushed level in ``[0.0, 1.0]``."""
        stage = self._stage
        if stage == EnvelopeStage.IDLE:
            self._level = 0.0
        elif stage == EnvelopeStage.DELAY:
            if self._delay_remaining > 1:
                self._delay_remaining -= 1
                self._level = 0.0
            else:
                self._delay_remaining = 0
                self._stage = EnvelopeStage.ATTACK
                self._stage_pos = 0.0
                self._stage_start_level = 0.0
                self._level = 0.0
        elif stage == EnvelopeStage.ATTACK:
            self._stage_pos = min(1.0, self._stage_pos + self._attack_inc)
            self._level = convex_mix(self._stage_start_level, 1.0, self._stage_pos)
            if self._stage_pos >= 1.0:
                self._level = 1.0
                self._advance_from_attack()
        elif stage == EnvelopeStage.DECAY1:
            self._stage_pos = min(1.0, self._stage_pos + self._decay1_inc)
            self._level = convex_mix(1.0, self._config.break_level, self._stage_pos)
            if self._stage_pos >= 1.0:
                self._level = self._config.break_level
                self._advance_from_decay1()
        elif stage == EnvelopeStage.DECAY2:
            self._stage_pos = min(1.0, self._stage_pos + self._decay2_inc)
            self._level = convex_mix(
                self._config.break_level,
                self._config.sustain_level,
                self._stage_pos,
            )
            if self._stage_pos >= 1.0:
                self._level = self._config.sustain_level
                self._stage_pos = 0.0
                self._stage = EnvelopeStage.SUSTAIN
        elif stage == EnvelopeStage.SUSTAIN:
            self._level = self._config.sustain_level
        elif stage == EnvelopeStage.RELEASE:
            self._stage_pos = min(1.0, self._stage_pos + self._release_inc)
            self._level = convex_mix(self._stage_start_level, 0.0, self._stage_pos)
            if self._stage_pos >= 1.0:
                self._level = 0.0
                self._stage_pos = 0.0
                self._stage_start_level = 0.0
                self._stage = EnvelopeStage.IDLE

        flushed = flush_denormal(self._level)
        self._level = max(0.0, min(1.0, flushed))
        return self._level


class LfoWaveform(Enum):
    """Supported LFO waveforms."""

    SINE = "Sine"
    TRIANGLE = "Triangle"
    SAW = "Saw"
    SQUARE = "Square"


@dataclass(slots=True)
class LfoConfig:
    """Configuration for the per-voice LFO."""

    waveform: LfoWaveform = LfoWaveform.SINE
    rate_hz: float = 4.5
    initial_phase: float = 0.0

    def validate(self) -> LfoConfig:
        """Validate LFO configuration bounds and return a clean copy."""
        if not isinstance(self.waveform, LfoWaveform):
            raise SynthError.invalid_parameter("lfo_waveform")
        return LfoConfig(
            waveform=self.waveform,
            rate_hz=validate_range("lfo_rate_hz", self.rate_hz, 0.0, MAX_LFO_HZ),
            initial_phase=validate_unit("lfo_initial_phase", self.initial_phase),
        )


class Lfo:
    """Deterministic per-voice LFO."""

    __slots__ = ("_config", "_phase", "_phase_inc", "_sample_rate_hz")

    def __init__(self, sample_rate_hz: float, config: LfoConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, LfoConfig):
            raise SynthError.invalid_parameter("lfo_config")
        clean_cfg = config.validate()
        self._config: LfoConfig = clean_cfg
        self._sample_rate_hz: float = sr
        self._phase: float = wrap_phase(clean_cfg.initial_phase, 1.0)
        self._phase_inc: float = 0.0
        self._recompute_inc()

    def _recompute_inc(self) -> None:
        if (
            self._config.rate_hz <= 0.0
            or self._config.rate_hz >= 0.495 * self._sample_rate_hz
        ):
            self._phase_inc = 0.0
        else:
            self._phase_inc = self._config.rate_hz / self._sample_rate_hz

    def clone(self) -> Lfo:
        """Create an independent copy for transactional staging."""
        copy = Lfo.__new__(Lfo)
        copy._config = self._config.validate()
        copy._sample_rate_hz = self._sample_rate_hz
        copy._phase = self._phase
        copy._phase_inc = self._phase_inc
        return copy

    def copy_from(self, other: Lfo) -> None:
        """Copy state from ``other`` into ``self``."""
        if not isinstance(other, Lfo):
            raise SynthError.invalid_parameter("lfo")
        self._config = other._config
        self._sample_rate_hz = other._sample_rate_hz
        self._phase = other._phase
        self._phase_inc = other._phase_inc

    def set_config(self, config: LfoConfig) -> None:
        """Update configuration without losing sample rate."""
        if not isinstance(config, LfoConfig):
            raise SynthError.invalid_parameter("lfo_config")
        self._config = config.validate()
        self._recompute_inc()

    def set_sample_rate(self, sample_rate_hz: float) -> None:
        """Update sample rate and recompute phase increment."""
        self._sample_rate_hz = validate_sample_rate(sample_rate_hz)
        self._recompute_inc()

    def trigger(self) -> None:
        """Reset phase to ``initial_phase``."""
        self._phase = wrap_phase(self._config.initial_phase, 1.0)

    def next_sample(self) -> float:
        """Advance one sample and emit a bipolar value in ``[-1.0, 1.0]``."""
        p = self._phase
        wf = self._config.waveform
        if wf == LfoWaveform.SINE:
            out = math.sin(p * _TAU)
        elif wf == LfoWaveform.TRIANGLE:
            if p < 0.25:
                out = 4.0 * p
            elif p < 0.75:
                out = 2.0 - 4.0 * p
            else:
                out = 4.0 * p - 4.0
        elif wf == LfoWaveform.SAW:
            out = 2.0 * p - 1.0
        else:
            out = 1.0 if p < 0.5 else -1.0

        self._phase = wrap_phase(self._phase + self._phase_inc, 1.0)
        return flush_denormal(out)
