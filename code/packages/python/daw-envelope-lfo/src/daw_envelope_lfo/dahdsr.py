"""Sample-accurate 6-stage DAHDSR envelope generator (`DAW01`)."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum

from daw_envelope_lfo.curve import CurveShape, shape_unit
from daw_envelope_lfo.error import (
    EnvelopeLfoError,
    _flush_denormal_unchecked,
    checked_sum_samples,
    duration_to_samples,
    validate_block_len,
    validate_sample_rate,
    validate_unit_interval,
)


class DahdsrStage(Enum):
    """Active phase of a ``DahdsrEnvelope``."""

    IDLE = "Idle"
    DELAY = "Delay"
    ATTACK = "Attack"
    HOLD = "Hold"
    DECAY = "Decay"
    SUSTAIN = "Sustain"
    RELEASE = "Release"


class TriggerMode(Enum):
    """How ``DahdsrEnvelope.note_on`` behaves when a voice is already active."""

    RETRIGGER = "Retrigger"
    LEGATO = "Legato"
    STEAL = "Steal"


@dataclass(frozen=True, slots=True)
class DahdsrConfig:
    """Parameters configuring a ``DahdsrEnvelope``."""

    delay_seconds: float = 0.0
    attack_seconds: float = 0.01
    hold_seconds: float = 0.0
    decay_seconds: float = 0.1
    sustain_level: float = 0.7
    release_seconds: float = 0.2
    attack_curve: CurveShape = CurveShape.LINEAR
    decay_curve: CurveShape = CurveShape.LOGARITHMIC
    release_curve: CurveShape = CurveShape.LOGARITHMIC
    trigger_mode: TriggerMode = TriggerMode.RETRIGGER


class DahdsrEnvelope:
    """Sample-accurate DAHDSR envelope generator."""

    def __init__(self, sample_rate_hz: float, config: DahdsrConfig) -> None:
        rate = validate_sample_rate(sample_rate_hz)
        clean, counts = self._validate_config(rate, config)
        self._sample_rate_hz: float = rate
        self._config: DahdsrConfig = clean
        self._delay_samples: int = counts[0]
        self._attack_samples: int = counts[1]
        self._hold_samples: int = counts[2]
        self._decay_samples: int = counts[3]
        self._release_samples: int = counts[4]
        self._stage: DahdsrStage = DahdsrStage.IDLE
        self._stage_sample: int = 0
        self._level: float = 0.0
        self._attack_start_level: float = 0.0
        self._release_start_level: float = 0.0

    @staticmethod
    def _validate_config(
        sample_rate_hz: float, config: DahdsrConfig
    ) -> tuple[DahdsrConfig, tuple[int, int, int, int, int]]:
        if not isinstance(config, DahdsrConfig):
            raise EnvelopeLfoError.out_of_range("config", "expected DahdsrConfig")
        if (
            not isinstance(config.attack_curve, CurveShape)
            or not isinstance(config.decay_curve, CurveShape)
            or not isinstance(config.release_curve, CurveShape)
        ):
            raise EnvelopeLfoError.out_of_range("curve", "invalid CurveShape")
        if not isinstance(config.trigger_mode, TriggerMode):
            raise EnvelopeLfoError.out_of_range(
                "trigger_mode", "invalid TriggerMode"
            )
        sustain = validate_unit_interval("sustain_level", config.sustain_level)
        delay = duration_to_samples(
            "delay_seconds", config.delay_seconds, sample_rate_hz
        )
        attack = duration_to_samples(
            "attack_seconds", config.attack_seconds, sample_rate_hz
        )
        hold = duration_to_samples(
            "hold_seconds", config.hold_seconds, sample_rate_hz
        )
        decay = duration_to_samples(
            "decay_seconds", config.decay_seconds, sample_rate_hz
        )
        release = duration_to_samples(
            "release_seconds", config.release_seconds, sample_rate_hz
        )
        checked_sum_samples((delay, attack, hold, decay, release))
        clean = DahdsrConfig(
            delay_seconds=_flush_denormal_unchecked(float(config.delay_seconds)),
            attack_seconds=_flush_denormal_unchecked(float(config.attack_seconds)),
            hold_seconds=_flush_denormal_unchecked(float(config.hold_seconds)),
            decay_seconds=_flush_denormal_unchecked(float(config.decay_seconds)),
            sustain_level=sustain,
            release_seconds=_flush_denormal_unchecked(float(config.release_seconds)),
            attack_curve=config.attack_curve,
            decay_curve=config.decay_curve,
            release_curve=config.release_curve,
            trigger_mode=config.trigger_mode,
        )
        return clean, (delay, attack, hold, decay, release)

    def set_config(self, config: DahdsrConfig) -> None:
        """Update the envelope configuration after validating all fields."""
        clean, counts = self._validate_config(self._sample_rate_hz, config)
        self._config = clean
        (
            self._delay_samples,
            self._attack_samples,
            self._hold_samples,
            self._decay_samples,
            self._release_samples,
        ) = counts

    def set_sample_rate(self, sample_rate_hz: float) -> None:
        """Update the sample rate and recompute discrete stage lengths."""
        rate = validate_sample_rate(sample_rate_hz)
        _, counts = self._validate_config(rate, self._config)
        self._sample_rate_hz = rate
        (
            self._delay_samples,
            self._attack_samples,
            self._hold_samples,
            self._decay_samples,
            self._release_samples,
        ) = counts

    def stage(self) -> DahdsrStage:
        """Return the current envelope stage."""
        return self._stage

    def level(self) -> float:
        """Return the current output level in ``[0.0, 1.0]``."""
        return self._level

    def sample_rate_hz(self) -> float:
        """Return the configured sample rate in Hertz."""
        return self._sample_rate_hz

    def reset(self) -> None:
        """Reset immediately to ``DahdsrStage.IDLE`` with output ``0.0``."""
        self._stage = DahdsrStage.IDLE
        self._stage_sample = 0
        self._level = 0.0
        self._attack_start_level = 0.0
        self._release_start_level = 0.0

    def note_on(self) -> None:
        """Trigger note-on according to the configured ``TriggerMode``."""
        mode = self._config.trigger_mode
        if mode is TriggerMode.RETRIGGER:
            self._level = 0.0
            self._attack_start_level = 0.0
            self._enter_stage(DahdsrStage.DELAY)
        elif mode is TriggerMode.LEGATO:
            if self._stage is DahdsrStage.IDLE:
                self._level = 0.0
                self._attack_start_level = 0.0
                self._enter_stage(DahdsrStage.DELAY)
            elif self._stage is DahdsrStage.RELEASE:
                self._attack_start_level = self._level
                self._enter_stage(DahdsrStage.ATTACK)
        else:
            self._attack_start_level = self._level
            self._enter_stage(DahdsrStage.DELAY)

    def note_off(self) -> None:
        """Trigger note-off, transitioning into ``DahdsrStage.RELEASE`` if active."""
        if self._stage not in (DahdsrStage.IDLE, DahdsrStage.RELEASE):
            self._release_start_level = self._level
            self._enter_stage(DahdsrStage.RELEASE)

    def _enter_stage(self, target: DahdsrStage) -> None:
        """Enter ``target`` and skip zero-duration stages iteratively."""
        for _ in range(6):
            self._stage_sample = 0
            if target is DahdsrStage.DELAY:
                if self._delay_samples > 0:
                    self._stage = DahdsrStage.DELAY
                    return
                target = DahdsrStage.ATTACK
            elif target is DahdsrStage.ATTACK:
                if self._attack_samples > 0:
                    self._stage = DahdsrStage.ATTACK
                    return
                self._level = 1.0
                target = DahdsrStage.HOLD
            elif target is DahdsrStage.HOLD:
                if self._hold_samples > 0:
                    self._level = 1.0
                    self._stage = DahdsrStage.HOLD
                    return
                target = DahdsrStage.DECAY
            elif target is DahdsrStage.DECAY:
                if self._decay_samples > 0:
                    self._stage = DahdsrStage.DECAY
                    return
                self._level = self._config.sustain_level
                target = DahdsrStage.SUSTAIN
            elif target is DahdsrStage.SUSTAIN:
                self._level = self._config.sustain_level
                self._stage = DahdsrStage.SUSTAIN
                return
            elif target is DahdsrStage.RELEASE:
                if self._release_samples > 0:
                    self._stage = DahdsrStage.RELEASE
                    return
                self._level = 0.0
                target = DahdsrStage.IDLE
            else:
                self._level = 0.0
                self._stage = DahdsrStage.IDLE
                return

    def next_sample(self) -> float:
        """Advance the envelope by one sample and return output in ``[0.0, 1.0]``."""
        stage = self._stage
        if stage is DahdsrStage.IDLE:
            self._level = 0.0
            return 0.0
        if stage is DahdsrStage.DELAY:
            out = self._attack_start_level
            self._level = out
            self._stage_sample += 1
            if self._stage_sample >= self._delay_samples:
                self._enter_stage(DahdsrStage.ATTACK)
            return out
        if stage is DahdsrStage.ATTACK:
            n = max(self._attack_samples, 1)
            next_idx = self._stage_sample + 1
            u = next_idx / float(n)
            shaped = shape_unit(u, self._config.attack_curve)
            val = (
                self._attack_start_level
                + (1.0 - self._attack_start_level) * shaped
            )
            out = _flush_denormal_unchecked(min(max(val, 0.0), 1.0))
            self._level = out
            self._stage_sample = next_idx
            if self._stage_sample >= self._attack_samples:
                self._level = 1.0
                self._enter_stage(DahdsrStage.HOLD)
            return out
        if stage is DahdsrStage.HOLD:
            out = 1.0
            self._level = out
            self._stage_sample += 1
            if self._stage_sample >= self._hold_samples:
                self._enter_stage(DahdsrStage.DECAY)
            return out
        if stage is DahdsrStage.DECAY:
            n = max(self._decay_samples, 1)
            next_idx = self._stage_sample + 1
            u = next_idx / float(n)
            shaped = shape_unit(u, self._config.decay_curve)
            val = 1.0 + (self._config.sustain_level - 1.0) * shaped
            out = _flush_denormal_unchecked(min(max(val, 0.0), 1.0))
            self._level = out
            self._stage_sample = next_idx
            if self._stage_sample >= self._decay_samples:
                self._level = self._config.sustain_level
                self._enter_stage(DahdsrStage.SUSTAIN)
            return out
        if stage is DahdsrStage.SUSTAIN:
            self._level = self._config.sustain_level
            return self._level
        n = max(self._release_samples, 1)
        next_idx = self._stage_sample + 1
        u = next_idx / float(n)
        shaped = shape_unit(u, self._config.release_curve)
        val = self._release_start_level * (1.0 - shaped)
        out = _flush_denormal_unchecked(min(max(val, 0.0), 1.0))
        self._level = out
        self._stage_sample = next_idx
        if self._stage_sample >= self._release_samples:
            self._level = 0.0
            self._enter_stage(DahdsrStage.IDLE)
        return out

    def process_block(self, output: list[float]) -> None:
        """Fill ``output`` with sample-accurate envelope values."""
        if not isinstance(output, list):
            raise EnvelopeLfoError.out_of_range(
                "output", "output must be a mutable list"
            )
        validate_block_len(len(output))
        for i in range(len(output)):
            output[i] = self.next_sample()
