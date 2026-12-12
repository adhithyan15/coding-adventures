"""Shehnai — Quadruple-reed conical oboe physical & formant model (`IND03`).

Combines:
- Conical-bore waveguide with passive open-bell reflection loss and high-pass
  bell radiation emphasis
- Pressure-controlled double/quad-reed nonlinear valve
- Nasal/piercing formant bandpass bank (``<= MAX_FORMANTS = 16``, ``|p| < 1``)
- Continuous *gayaki* *meend*, *gamaka*, and *murki* pitch bends
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field

from indian_wind_bowed_reed.bore import (
    DcBlocker,
    FormantBank,
    FormantSpec,
    OnePoleLoss,
    PitchExpression,
    SplitMix64,
    WaveguideDelay,
    _phase_delay_samples,
)
from indian_wind_bowed_reed.error import (
    MAX_FORMANTS,
    MAX_POLE_RADIUS,
    MIN_FREQ_HZ,
    InstrumentError,
    flush_denormal_unchecked,
    safe_soft_clip,
    validate_frequency_hz,
    validate_non_negative_pole,
    validate_output_list,
    validate_positive_range_finite,
    validate_range_finite,
    validate_sample_rate,
    validate_sequence,
    validate_u64,
)


@dataclass(slots=True)
class ShehnaiConfig:
    """Configuration for a :class:`Shehnai` quadruple-reed conical oboe."""

    sample_rate_hz: float
    base_freq_hz: float
    breath_pressure: float = 0.78
    reed_stiffness: float = 0.72
    reed_damping: float = 0.24
    nasal_mix: float = 0.72
    meend_glide_seconds: float = 0.05
    gamaka_rate_hz: float = 6.2
    gamaka_depth_cents: float = 18.0
    formants: list[FormantSpec] = field(default_factory=list)
    seed: int = 0x5E4A_0001_0000_0001

    @classmethod
    def default_formants_for(cls, sample_rate_hz: float) -> list[FormantSpec]:
        """Return default piercing nasal formants adapted for ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        nyq_safe = min(sr * 0.42, 20_000.0)
        candidates = (
            FormantSpec(freq_hz=580.0, bandwidth_hz=110.0, gain=1.15),
            FormantSpec(freq_hz=1_220.0, bandwidth_hz=160.0, gain=1.55),
            FormantSpec(freq_hz=2_450.0, bandwidth_hz=240.0, gain=1.40),
            FormantSpec(freq_hz=3_400.0, bandwidth_hz=320.0, gain=0.95),
        )
        return [f for f in candidates if f.freq_hz <= nyq_safe]

    @classmethod
    def default_for(cls, sample_rate_hz: float) -> ShehnaiConfig:
        """Sensible default Shehnai configuration tuned near D4 (293.66 Hz)."""
        sr = validate_sample_rate(sample_rate_hz)
        formants = cls.default_formants_for(sr)
        return cls(
            sample_rate_hz=sr,
            base_freq_hz=min(293.664_767_917_407_6, sr * 0.40),
            formants=formants,
        )

    def validate(self) -> ShehnaiConfig:
        """Validate and canonicalize every field, rejecting > ``MAX_FORMANTS``."""
        sr = validate_sample_rate(self.sample_rate_hz)
        base_freq_hz = validate_frequency_hz("base_freq_hz", self.base_freq_hz, sr)
        breath_pressure = validate_range_finite(
            "breath_pressure", self.breath_pressure, 0.0, 1.5
        )
        reed_stiffness = validate_positive_range_finite(
            "reed_stiffness", self.reed_stiffness, 0.05, 1.0
        )
        reed_damping = validate_non_negative_pole("reed_damping", self.reed_damping)
        nasal_mix = validate_range_finite("nasal_mix", self.nasal_mix, 0.0, 1.0)
        PitchExpression(
            sr,
            base_freq_hz,
            self.meend_glide_seconds,
            self.gamaka_rate_hz,
            self.gamaka_depth_cents,
        )
        seq = validate_sequence("formants", self.formants)
        if len(seq) > MAX_FORMANTS:
            raise InstrumentError.limit_exceeded(
                "MAX_FORMANTS", len(seq), MAX_FORMANTS
            )
        clean_formants: list[FormantSpec] = []
        for spec in seq:
            if not isinstance(spec, FormantSpec):
                raise InstrumentError.invalid_configuration(
                    "all formant entries must be FormantSpec instances"
                )
            clean_formants.append(spec.validate(sr))
        seed = validate_u64("seed", self.seed)
        return ShehnaiConfig(
            sample_rate_hz=sr,
            base_freq_hz=base_freq_hz,
            breath_pressure=breath_pressure,
            reed_stiffness=reed_stiffness,
            reed_damping=reed_damping,
            nasal_mix=nasal_mix,
            meend_glide_seconds=flush_denormal_unchecked(
                float(self.meend_glide_seconds)
            ),
            gamaka_rate_hz=flush_denormal_unchecked(float(self.gamaka_rate_hz)),
            gamaka_depth_cents=flush_denormal_unchecked(
                float(self.gamaka_depth_cents)
            ),
            formants=clean_formants,
            seed=seed,
        )


class Shehnai:
    """Quadruple-reed conical oboe waveguide + formant synthesizer."""

    __slots__ = (
        "_sample_rate_hz",
        "_breath_pressure",
        "_prev_breath_pressure",
        "_reed_stiffness",
        "_reed_damping",
        "_nasal_mix",
        "_bore_delay",
        "_bore_loss",
        "_formants",
        "_loop_dc",
        "_dc_blocker",
        "_expr",
        "_rng",
        "_prev_bell_wave",
        "_seed",
    )

    def __init__(self, config: ShehnaiConfig) -> None:
        if not isinstance(config, ShehnaiConfig):
            raise InstrumentError.invalid_configuration(
                "config must be a ShehnaiConfig"
            )
        cfg = config.validate()
        max_delay = max(math.ceil(cfg.sample_rate_hz / MIN_FREQ_HZ), 16)
        dc_pole = min(
            max(math.exp(-2.0 * math.pi * 3.0 / cfg.sample_rate_hz), 0.95),
            MAX_POLE_RADIUS,
        )
        self._sample_rate_hz: float = cfg.sample_rate_hz
        self._breath_pressure: float = cfg.breath_pressure
        self._prev_breath_pressure: float = 0.0
        self._reed_stiffness: float = cfg.reed_stiffness
        self._reed_damping: float = cfg.reed_damping
        self._nasal_mix: float = cfg.nasal_mix
        self._bore_delay: WaveguideDelay = WaveguideDelay(max_delay)
        self._bore_loss: OnePoleLoss = OnePoleLoss(cfg.reed_damping)
        self._formants: FormantBank = FormantBank(cfg.formants, cfg.sample_rate_hz)
        self._loop_dc: DcBlocker = DcBlocker(dc_pole)
        self._dc_blocker: DcBlocker = DcBlocker(dc_pole)
        self._expr: PitchExpression = PitchExpression(
            cfg.sample_rate_hz,
            cfg.base_freq_hz,
            cfg.meend_glide_seconds,
            cfg.gamaka_rate_hz,
            cfg.gamaka_depth_cents,
        )
        self._rng: SplitMix64 = SplitMix64(cfg.seed)
        self._prev_bell_wave: float = 0.0
        self._seed: int = cfg.seed

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hz."""
        return self._sample_rate_hz

    def formant_count(self) -> int:
        """Number of active nasal formant filters (``<= MAX_FORMANTS``)."""
        return len(self._formants)

    def target_frequency_hz(self) -> float:
        """Current target frequency in Hz."""
        return self._expr.target_freq_hz()

    def set_breath_pressure(self, pressure: float) -> None:
        """Transactionally update breath pressure (``[0.0, 1.5]``)."""
        self._breath_pressure = validate_range_finite(
            "breath_pressure", pressure, 0.0, 1.5
        )

    def set_target_frequency(self, freq_hz: float) -> None:
        """Transactionally update continuous *meend* target frequency in Hz."""
        self._expr.set_target_frequency(freq_hz)

    def set_meend_cents(self, cents: float) -> None:
        """Transactionally update continuous *meend* offset in cents."""
        self._expr.set_meend_cents(cents)

    def set_gamaka(self, rate_hz: float, depth_cents: float) -> None:
        """Transactionally configure *gamaka* vibrato."""
        self._expr.set_gamaka(rate_hz, depth_cents)

    def trigger_murki(self, depth_cents: float, duration_seconds: float) -> None:
        """Transactionally trigger a fast *murki* ornament."""
        self._expr.trigger_murki(depth_cents, duration_seconds)

    def reset(self) -> None:
        """Reset waveguide, formant bank, and PRNG state deterministically."""
        self._bore_delay.reset()
        self._bore_loss.reset()
        self._formants.reset()
        self._loop_dc.reset()
        self._dc_blocker.reset()
        self._expr.reset()
        self._rng = SplitMix64(self._seed)
        self._prev_breath_pressure = 0.0
        self._prev_bell_wave = 0.0

    def process_sample(self) -> float:
        """Synthesize one audio sample."""
        freq_hz = self._expr.next_freq_hz()
        phase_delay = _phase_delay_samples(
            self._reed_damping, freq_hz, self._sample_rate_hz
        )
        delay_samples = max(self._sample_rate_hz / freq_hz - phase_delay, 2.0)

        bore_raw = self._bore_delay.read_fractional(delay_samples)
        bore_filtered = self._bore_loss.process(bore_raw)
        bore_ac = self._loop_dc.process(bore_filtered)

        breath_step = self._breath_pressure - self._prev_breath_pressure
        self._prev_breath_pressure = self._breath_pressure
        noise = self._rng.next_bipolar_f64() * 0.015 * self._breath_pressure

        reed_gain = (
            1.15
            + 1.25 * self._breath_pressure * (0.4 + 0.6 * self._reed_stiffness)
            if self._breath_pressure > 0.05
            else 0.0
        )
        drive = bore_ac * reed_gain + breath_step * 0.65 + noise
        if not math.isfinite(drive):
            raise InstrumentError.non_finite_output()
        x = min(max(drive, -1.15), 1.15)
        reed_out = min(
            max(x - 0.22 * x * x - 0.55 * x * x * x, -1.0), 1.0
        )

        bore_in = safe_soft_clip(0.86 * bore_ac + 0.48 * reed_out)
        self._bore_delay.push(bore_in)

        bell_rad = 0.72 * bore_ac - 0.42 * self._prev_bell_wave
        self._prev_bell_wave = flush_denormal_unchecked(bore_ac)

        nasal = self._formants.process(bell_rad)
        mixed = (1.0 - self._nasal_mix) * bell_rad + self._nasal_mix * nasal
        blocked = self._dc_blocker.process(mixed)
        return safe_soft_clip(blocked * 1.15)

    def render_block(self, output: list[float]) -> None:
        """Render ``len(output)`` samples into a mutable ``list``."""
        n = validate_output_list(output)
        for idx in range(n):
            output[idx] = self.process_sample()
