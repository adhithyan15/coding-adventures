"""Bansuri — North/South Indian bamboo side-blown flute physical model (`IND03`).

Combines:
- Embouchure air-jet delay line (``jet_ratio * bore_delay``) + nonlinear jet
  deflection (``x - x^3``)
- Deterministic ``SplitMix64`` breath turbulence noise filtered through a
  passive one-pole shaper
- Cylindrical acoustic bore waveguide with passive ``OnePoleLoss`` and
  ``DcBlocker``
- Continuous half-hole / finger-hole *meend* pitch glide plus *gamaka* and
  *murki* ornaments
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from indian_wind_bowed_reed.bore import (
    DcBlocker,
    OnePoleLoss,
    PitchExpression,
    SplitMix64,
    WaveguideDelay,
    _phase_delay_samples,
)
from indian_wind_bowed_reed.error import (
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
    validate_u64,
)


@dataclass(slots=True)
class BansuriConfig:
    """Configuration for a :class:`Bansuri` side-blown bamboo flute."""

    sample_rate_hz: float
    base_freq_hz: float
    breath_pressure: float = 0.65
    breath_noise_level: float = 0.04
    jet_ratio: float = 0.48
    bore_damping: float = 0.35
    meend_glide_seconds: float = 0.06
    gamaka_rate_hz: float = 5.5
    gamaka_depth_cents: float = 12.0
    seed: int = 0xBA50_0001_0000_0001

    @classmethod
    def default_for(cls, sample_rate_hz: float) -> BansuriConfig:
        """Sensible default Bansuri configuration tuned near E4 (329.63 Hz)."""
        sr = validate_sample_rate(sample_rate_hz)
        return cls(
            sample_rate_hz=sr,
            base_freq_hz=min(329.627_556_912_869_9, sr * 0.40),
        )

    def validate(self) -> BansuriConfig:
        """Validate all fields and return a canonicalized copy."""
        sr = validate_sample_rate(self.sample_rate_hz)
        base_freq_hz = validate_frequency_hz("base_freq_hz", self.base_freq_hz, sr)
        breath_pressure = validate_range_finite(
            "breath_pressure", self.breath_pressure, 0.0, 1.5
        )
        breath_noise_level = validate_range_finite(
            "breath_noise_level", self.breath_noise_level, 0.0, 0.5
        )
        jet_ratio = validate_positive_range_finite(
            "jet_ratio", self.jet_ratio, 0.1, 0.9
        )
        bore_damping = validate_non_negative_pole("bore_damping", self.bore_damping)
        PitchExpression(
            sr,
            base_freq_hz,
            self.meend_glide_seconds,
            self.gamaka_rate_hz,
            self.gamaka_depth_cents,
        )
        seed = validate_u64("seed", self.seed)
        return BansuriConfig(
            sample_rate_hz=sr,
            base_freq_hz=base_freq_hz,
            breath_pressure=breath_pressure,
            breath_noise_level=breath_noise_level,
            jet_ratio=jet_ratio,
            bore_damping=bore_damping,
            meend_glide_seconds=flush_denormal_unchecked(
                float(self.meend_glide_seconds)
            ),
            gamaka_rate_hz=flush_denormal_unchecked(float(self.gamaka_rate_hz)),
            gamaka_depth_cents=flush_denormal_unchecked(
                float(self.gamaka_depth_cents)
            ),
            seed=seed,
        )


class Bansuri:
    """Bamboo side-blown flute waveguide synthesizer."""

    __slots__ = (
        "_sample_rate_hz",
        "_breath_pressure",
        "_prev_breath_pressure",
        "_breath_noise_level",
        "_jet_ratio",
        "_bore_damping",
        "_bore_delay",
        "_jet_delay",
        "_bore_loss",
        "_noise_shaper",
        "_loop_dc",
        "_dc_blocker",
        "_expr",
        "_rng",
        "_seed",
    )

    def __init__(self, config: BansuriConfig) -> None:
        if not isinstance(config, BansuriConfig):
            raise InstrumentError.invalid_configuration(
                "config must be a BansuriConfig"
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
        self._breath_noise_level: float = cfg.breath_noise_level
        self._jet_ratio: float = cfg.jet_ratio
        self._bore_damping: float = cfg.bore_damping
        self._bore_delay: WaveguideDelay = WaveguideDelay(max_delay)
        self._jet_delay: WaveguideDelay = WaveguideDelay(max_delay)
        self._bore_loss: OnePoleLoss = OnePoleLoss(cfg.bore_damping)
        self._noise_shaper: OnePoleLoss = OnePoleLoss(0.45)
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
        self._seed: int = cfg.seed

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hz."""
        return self._sample_rate_hz

    def breath_pressure(self) -> float:
        """Current breath pressure in ``[0.0, 1.5]``."""
        return self._breath_pressure

    def target_frequency_hz(self) -> float:
        """Current target frequency (base + target *meend*) in Hz."""
        return self._expr.target_freq_hz()

    def set_breath_pressure(self, pressure: float) -> None:
        """Transactionally set breath blowing pressure (``[0.0, 1.5]``)."""
        self._breath_pressure = validate_range_finite(
            "breath_pressure", pressure, 0.0, 1.5
        )

    def set_target_frequency(self, freq_hz: float) -> None:
        """Transactionally set continuous *meend* target frequency in Hz."""
        self._expr.set_target_frequency(freq_hz)

    def set_meend_cents(self, cents: float) -> None:
        """Transactionally set continuous *meend* pitch bend in cents."""
        self._expr.set_meend_cents(cents)

    def set_meend_glide_seconds(self, seconds: float) -> None:
        """Transactionally set *meend* glide time constant in seconds."""
        self._expr.set_glide_seconds(seconds)

    def set_gamaka(self, rate_hz: float, depth_cents: float) -> None:
        """Transactionally configure *gamaka* (*kampita*) vibrato rate and depth."""
        self._expr.set_gamaka(rate_hz, depth_cents)

    def trigger_murki(self, depth_cents: float, duration_seconds: float) -> None:
        """Transactionally trigger a fast ornamental *murki* inflection."""
        self._expr.trigger_murki(depth_cents, duration_seconds)

    def reset(self) -> None:
        """Reset waveguide, filter, and PRNG state deterministically."""
        self._bore_delay.reset()
        self._jet_delay.reset()
        self._bore_loss.reset()
        self._noise_shaper.reset()
        self._loop_dc.reset()
        self._dc_blocker.reset()
        self._expr.reset()
        self._rng = SplitMix64(self._seed)
        self._prev_breath_pressure = 0.0

    def process_sample(self) -> float:
        """Synthesize one audio sample."""
        freq_hz = self._expr.next_freq_hz()
        phase_delay = _phase_delay_samples(
            self._bore_damping, freq_hz, self._sample_rate_hz
        )
        bore_delay_samples = max(self._sample_rate_hz / freq_hz - phase_delay, 2.0)
        jet_delay_samples = max(bore_delay_samples * self._jet_ratio, 1.0)

        raw_noise = self._rng.next_bipolar_f64()
        shaped_noise = self._noise_shaper.process(raw_noise)
        breath_turbulence = (
            self._breath_pressure * self._breath_noise_level * shaped_noise
        )

        bore_raw = self._bore_delay.read_fractional(bore_delay_samples)
        bore_filtered = self._bore_loss.process(bore_raw)
        bore_ac = self._loop_dc.process(bore_filtered)

        breath_step = self._breath_pressure - self._prev_breath_pressure
        self._prev_breath_pressure = self._breath_pressure
        jet_drive = breath_step * 0.35 + breath_turbulence - bore_ac
        if not math.isfinite(jet_drive):
            raise InstrumentError.non_finite_output()

        jet_delayed = self._jet_delay.read_fractional(jet_delay_samples)
        self._jet_delay.push(jet_drive)

        jet_gain = (
            1.35 + 1.25 * self._breath_pressure
            if self._breath_pressure > 0.05
            else 0.0
        )
        scaled_jet = min(max(jet_delayed * jet_gain, -1.05), 1.05)
        jet_out = min(
            max(scaled_jet - scaled_jet * scaled_jet * scaled_jet, -1.0), 1.0
        )

        bore_in = safe_soft_clip(0.90 * bore_ac + 0.42 * jet_out)
        self._bore_delay.push(bore_in)

        blocked = self._dc_blocker.process(bore_ac + 0.15 * breath_turbulence)
        return safe_soft_clip(blocked * 1.15)

    def render_block(self, output: list[float]) -> None:
        """Render ``len(output)`` samples into a mutable ``list``."""
        n = validate_output_list(output)
        for idx in range(n):
            output[idx] = self.process_sample()
