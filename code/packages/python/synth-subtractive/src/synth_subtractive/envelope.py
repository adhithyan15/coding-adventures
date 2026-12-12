"""Per-voice ADSR envelope generator and LFO modulation source (`SYN01`).

Provides sample-accurate ``AdsrEnvelope`` (linear attack, exponential -60 dB
decay/release, zero-duration guards, FTZ ``1.0e-30`` coefficient hygiene) and
deterministic ``Lfo`` (``Sine``, ``Triangle``, ``Saw``, ``Square``, and
``SplitMix64`` ``SampleAndHold``).
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum

from synth_subtractive.error import (
    MAX_ADSR_SECONDS,
    MAX_LFO_RATE_HZ,
    SplitMix64,
    SynthError,
    flush_coeff,
    validate_range,
    validate_sample_rate,
    validate_u64,
    validate_unit,
)

_LN_1000: float = 6.907_755_278_982_137
_ENV_IDLE_EPSILON: float = 1.0e-6
_TAU: float = 2.0 * math.pi


class AdsrStage(Enum):
    """Active stage of an ``AdsrEnvelope``."""

    IDLE = "Idle"
    ATTACK = "Attack"
    DECAY = "Decay"
    SUSTAIN = "Sustain"
    RELEASE = "Release"


@dataclass
class AdsrConfig:
    """Configuration for ``AdsrEnvelope``."""

    attack_seconds: float = 0.005
    decay_seconds: float = 0.15
    sustain_level: float = 0.7
    release_seconds: float = 0.25


def _validate_adsr_config(config: object) -> AdsrConfig:
    if not isinstance(config, AdsrConfig):
        raise SynthError.out_of_range("config", "expected AdsrConfig")
    atk = validate_range("attack_seconds", config.attack_seconds, 0.0, MAX_ADSR_SECONDS)
    dec = validate_range("decay_seconds", config.decay_seconds, 0.0, MAX_ADSR_SECONDS)
    sus = validate_unit("sustain_level", config.sustain_level)
    rel = validate_range(
        "release_seconds", config.release_seconds, 0.0, MAX_ADSR_SECONDS
    )
    return AdsrConfig(
        attack_seconds=atk,
        decay_seconds=dec,
        sustain_level=sus,
        release_seconds=rel,
    )


class AdsrEnvelope:
    """Sample-accurate ADSR envelope generator with FTZ coefficient hygiene."""

    __slots__ = (
        "_attack_rate",
        "_config",
        "_decay_coeff",
        "_level",
        "_release_coeff",
        "_sample_rate_hz",
        "_stage",
    )

    def __init__(self, sample_rate_hz: float, config: AdsrConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        cfg = _validate_adsr_config(config)
        self._sample_rate_hz: float = sr
        self._config: AdsrConfig = cfg
        self._stage: AdsrStage = AdsrStage.IDLE
        self._level: float = 0.0
        self._attack_rate: float = 0.0
        self._decay_coeff: float = 0.0
        self._release_coeff: float = 0.0
        self._recompute_coeffs()

    def clone(self) -> AdsrEnvelope:
        """Return an independent copy of this envelope."""
        copy = AdsrEnvelope.__new__(AdsrEnvelope)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._config = AdsrConfig(
            attack_seconds=self._config.attack_seconds,
            decay_seconds=self._config.decay_seconds,
            sustain_level=self._config.sustain_level,
            release_seconds=self._config.release_seconds,
        )
        copy._stage = self._stage
        copy._level = self._level
        copy._attack_rate = self._attack_rate
        copy._decay_coeff = self._decay_coeff
        copy._release_coeff = self._release_coeff
        return copy

    def _recompute_coeffs(self) -> None:
        attack_samples = self._config.attack_seconds * self._sample_rate_hz
        if attack_samples <= 1.0:
            self._attack_rate = 1.0
        else:
            self._attack_rate = flush_coeff(1.0 / attack_samples)

        decay_samples = self._config.decay_seconds * self._sample_rate_hz
        if decay_samples <= 1.0e-12:
            self._decay_coeff = 0.0
        else:
            tau = self._config.decay_seconds / _LN_1000
            arg = max(-700.0, -1.0 / (tau * self._sample_rate_hz))
            self._decay_coeff = flush_coeff(math.exp(arg))

        release_samples = self._config.release_seconds * self._sample_rate_hz
        if release_samples <= 1.0e-12:
            self._release_coeff = 0.0
        else:
            tau = self._config.release_seconds / _LN_1000
            arg = max(-700.0, -1.0 / (tau * self._sample_rate_hz))
            self._release_coeff = flush_coeff(math.exp(arg))

    def set_config(self, config: AdsrConfig) -> None:
        """Update ADSR parameters transactionally (**CWE-20**)."""
        self._config = _validate_adsr_config(config)
        self._recompute_coeffs()

    def trigger(self, reset_level: bool = True) -> None:
        """Trigger the envelope (``Attack`` stage)."""
        if not isinstance(reset_level, bool):
            raise SynthError.out_of_range("reset_level", "reset_level must be a bool")
        if reset_level:
            self._level = 0.0
        if self._attack_rate >= 1.0:
            self._level = 1.0
            self._enter_decay_or_sustain()
        else:
            self._stage = AdsrStage.ATTACK

    def release(self) -> None:
        """Release the envelope (``Release`` stage)."""
        if self._stage is AdsrStage.IDLE:
            return
        if self._release_coeff == 0.0 or self._level <= _ENV_IDLE_EPSILON:
            self._level = 0.0
            self._stage = AdsrStage.IDLE
        else:
            self._stage = AdsrStage.RELEASE

    def reset(self) -> None:
        """Immediately reset the envelope to ``AdsrStage.IDLE`` with level ``0.0``."""
        self._stage = AdsrStage.IDLE
        self._level = 0.0

    def stage(self) -> AdsrStage:
        """Return the current ADSR stage."""
        return self._stage

    def is_idle(self) -> bool:
        """Return ``True`` if the envelope is currently ``AdsrStage.IDLE``."""
        return self._stage is AdsrStage.IDLE

    def level(self) -> float:
        """Return the current envelope amplitude in ``[0.0, 1.0]``."""
        return self._level

    def _enter_decay_or_sustain(self) -> None:
        if self._decay_coeff == 0.0:
            self._level = flush_coeff(self._config.sustain_level)
            self._stage = AdsrStage.SUSTAIN
        else:
            self._stage = AdsrStage.DECAY

    def next_sample(self) -> float:
        """Advance the envelope by one sample and return a value in ``[0.0, 1.0]``."""
        stage = self._stage
        if stage is AdsrStage.IDLE:
            self._level = 0.0
        elif stage is AdsrStage.ATTACK:
            nxt = self._level + self._attack_rate
            if nxt >= 1.0:
                self._level = 1.0
                self._enter_decay_or_sustain()
            else:
                self._level = flush_coeff(nxt)
        elif stage is AdsrStage.DECAY:
            target = self._config.sustain_level
            nxt = target + self._decay_coeff * (self._level - target)
            if abs(nxt - target) <= _ENV_IDLE_EPSILON:
                self._level = flush_coeff(target)
                self._stage = AdsrStage.SUSTAIN
            else:
                self._level = flush_coeff(max(0.0, min(1.0, nxt)))
        elif stage is AdsrStage.SUSTAIN:
            self._level = flush_coeff(self._config.sustain_level)
        else:
            nxt = self._release_coeff * self._level
            if nxt <= _ENV_IDLE_EPSILON:
                self._level = 0.0
                self._stage = AdsrStage.IDLE
            else:
                self._level = flush_coeff(nxt)
        return self._level


class LfoWaveform(Enum):
    """Low-frequency oscillator waveform shape."""

    SINE = "Sine"
    TRIANGLE = "Triangle"
    SAW = "Saw"
    SQUARE = "Square"
    SAMPLE_AND_HOLD = "SampleAndHold"


@dataclass
class LfoConfig:
    """Configuration for ``Lfo``."""

    waveform: LfoWaveform = LfoWaveform.SINE
    rate_hz: float = 2.0
    bipolar: bool = True
    seed: int = 0x4C46_4F5F_5359_4E31


def _validate_lfo_config(config: object) -> LfoConfig:
    if not isinstance(config, LfoConfig):
        raise SynthError.out_of_range("config", "expected LfoConfig")
    if not isinstance(config.waveform, LfoWaveform):
        raise SynthError.out_of_range("waveform", "expected LfoWaveform")
    rate = validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ)
    if not isinstance(config.bipolar, bool):
        raise SynthError.out_of_range("bipolar", "bipolar must be a bool")
    seed = validate_u64("seed", config.seed)
    return LfoConfig(
        waveform=config.waveform,
        rate_hz=rate,
        bipolar=config.bipolar,
        seed=seed,
    )


class Lfo:
    """Deterministic per-voice Low-Frequency Oscillator (``Lfo``)."""

    __slots__ = (
        "_config",
        "_dt",
        "_held_sample",
        "_phase",
        "_rng",
        "_sample_rate_hz",
    )

    def __init__(self, sample_rate_hz: float, config: LfoConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        cfg = _validate_lfo_config(config)
        self._sample_rate_hz: float = sr
        self._config: LfoConfig = cfg
        self._phase: float = 0.0
        self._dt: float = flush_coeff(cfg.rate_hz / sr)
        self._rng: SplitMix64 = SplitMix64(cfg.seed)
        self._held_sample: float = self._rng.next_bipolar_f64()

    def clone(self) -> Lfo:
        """Return an independent copy of this LFO."""
        copy = Lfo.__new__(Lfo)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._config = LfoConfig(
            waveform=self._config.waveform,
            rate_hz=self._config.rate_hz,
            bipolar=self._config.bipolar,
            seed=self._config.seed,
        )
        copy._phase = self._phase
        copy._dt = self._dt
        copy._rng = self._rng.clone()
        copy._held_sample = self._held_sample
        return copy

    def reset(self) -> None:
        """Reset LFO phase and sample-and-hold PRNG deterministically."""
        self._phase = 0.0
        self._rng = SplitMix64(self._config.seed)
        self._held_sample = self._rng.next_bipolar_f64()

    def set_config(self, config: LfoConfig) -> None:
        """Update LFO configuration transactionally (**CWE-20**)."""
        cfg = _validate_lfo_config(config)
        self._dt = flush_coeff(cfg.rate_hz / self._sample_rate_hz)
        self._config = cfg

    def next_sample(self) -> float:
        """Advance the LFO by one sample and return bipolar or unipolar value."""
        p = self._phase
        if p < 0.0 or p >= 1.0:
            p = p - math.floor(p)
        wf = self._config.waveform
        if wf is LfoWaveform.SINE:
            bipolar = math.sin(_TAU * p)
        elif wf is LfoWaveform.TRIANGLE:
            if p < 0.25:
                bipolar = 4.0 * p
            elif p < 0.75:
                bipolar = 2.0 - 4.0 * p
            else:
                bipolar = 4.0 * p - 4.0
        elif wf is LfoWaveform.SAW:
            bipolar = 2.0 * p - 1.0
        elif wf is LfoWaveform.SQUARE:
            bipolar = 1.0 if p < 0.5 else -1.0
        else:
            bipolar = self._held_sample

        bipolar = max(-1.0, min(1.0, bipolar))
        out = bipolar if self._config.bipolar else 0.5 * (bipolar + 1.0)

        nxt_p = p + self._dt
        if nxt_p >= 1.0:
            nxt_p -= math.floor(nxt_p)
            if wf is LfoWaveform.SAMPLE_AND_HOLD:
                self._held_sample = self._rng.next_bipolar_f64()
        self._phase = nxt_p
        return flush_coeff(out)
