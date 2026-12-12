"""Resonant ZDF State Variable Filter & 24 dB/oct Ladder Filter (`SYN01`).

Both filters enforce bounded cutoff (``20.0..=0.45 * sr``), overflow-safe
``tanh`` saturation, proved stability on all finite inputs, FTZ (``1.0e-30``)
hygiene, and strictly transactional block processing.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum

from synth_subtractive.error import (
    FILTER_NYQUIST_RATIO,
    MAX_FILTER_DRIVE,
    MAX_LADDER_RESONANCE,
    MAX_SVF_RESONANCE,
    MIN_CUTOFF_HZ,
    MIN_FILTER_DRIVE,
    SynthError,
    finalize_energy_sq,
    flush_coeff,
    flush_denormal,
    safe_tanh,
    safe_tanh_scaled,
    validate_filter_cutoff,
    validate_mutable_mono_list,
    validate_range,
    validate_readonly_sequence,
    validate_sample_rate,
)

_PI: float = math.pi


class FilterMode(Enum):
    """Filter response mode shared by ``ZdfSvfFilter`` and ``LadderFilter``."""

    LOWPASS = "Lowpass"
    HIGHPASS = "Highpass"
    BANDPASS = "Bandpass"
    NOTCH = "Notch"


@dataclass
class ZdfSvfConfig:
    """Configuration for ``ZdfSvfFilter``."""

    mode: FilterMode = FilterMode.LOWPASS
    cutoff_hz: float = 1_000.0
    resonance: float = 0.25
    drive: float = 1.0


def _validate_svf_config(config: object, sr: float) -> ZdfSvfConfig:
    if not isinstance(config, ZdfSvfConfig):
        raise SynthError.out_of_range("config", "expected ZdfSvfConfig")
    if not isinstance(config.mode, FilterMode):
        raise SynthError.out_of_range("mode", "expected FilterMode")
    fc = validate_filter_cutoff(config.cutoff_hz, sr)
    res = validate_range("resonance", config.resonance, 0.0, MAX_SVF_RESONANCE)
    drv = validate_range("drive", config.drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE)
    return ZdfSvfConfig(mode=config.mode, cutoff_hz=fc, resonance=res, drive=drv)


class ZdfSvfFilter:
    """Zero-Delay-Feedback Trapezoidal State Variable Filter (12 dB/oct)."""

    __slots__ = (
        "_a1",
        "_a2",
        "_a3",
        "_config",
        "_g",
        "_ic1eq",
        "_ic2eq",
        "_k",
        "_sample_rate_hz",
    )

    def __init__(self, sample_rate_hz: float, config: ZdfSvfConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        cfg = _validate_svf_config(config, sr)
        self._sample_rate_hz: float = sr
        self._config: ZdfSvfConfig = cfg
        self._g: float = 0.0
        self._k: float = 0.0
        self._a1: float = 0.0
        self._a2: float = 0.0
        self._a3: float = 0.0
        self._ic1eq: float = 0.0
        self._ic2eq: float = 0.0
        self._recompute_coeffs()

    def clone(self) -> ZdfSvfFilter:
        """Return an independent copy of this filter."""
        copy = ZdfSvfFilter.__new__(ZdfSvfFilter)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._config = ZdfSvfConfig(
            mode=self._config.mode,
            cutoff_hz=self._config.cutoff_hz,
            resonance=self._config.resonance,
            drive=self._config.drive,
        )
        copy._g = self._g
        copy._k = self._k
        copy._a1 = self._a1
        copy._a2 = self._a2
        copy._a3 = self._a3
        copy._ic1eq = self._ic1eq
        copy._ic2eq = self._ic2eq
        return copy

    def sample_rate_hz(self) -> float:
        """Return the configured sample rate in Hertz."""
        return self._sample_rate_hz

    def config(self) -> ZdfSvfConfig:
        """Return a defensive copy of the filter configuration."""
        return ZdfSvfConfig(
            mode=self._config.mode,
            cutoff_hz=self._config.cutoff_hz,
            resonance=self._config.resonance,
            drive=self._config.drive,
        )

    def g_coeff(self) -> float:
        """Return the stored normalized integrator gain ``g``."""
        return self._g

    def reset(self) -> None:
        """Reset integrator state to zero."""
        self._ic1eq = 0.0
        self._ic2eq = 0.0

    def set_params(self, cutoff_hz: float, resonance: float, drive: float) -> None:
        """Update filter cutoff, resonance, and drive transactionally (**CWE-20**)."""
        fc = validate_filter_cutoff(cutoff_hz, self._sample_rate_hz)
        res = validate_range("resonance", resonance, 0.0, MAX_SVF_RESONANCE)
        drv = validate_range("drive", drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE)
        self._config.cutoff_hz = fc
        self._config.resonance = res
        self._config.drive = drv
        self._recompute_coeffs()

    def set_cutoff(self, cutoff_hz: float) -> None:
        """Update filter cutoff frequency in Hertz (``20.0..=0.45 * sr``)."""
        fc = validate_filter_cutoff(cutoff_hz, self._sample_rate_hz)
        self._config.cutoff_hz = fc
        self._recompute_coeffs()

    def set_cutoff_clamped(self, cutoff_hz: float) -> None:
        """Clamp and update cutoff for per-sample modulation."""
        max_hz = max(MIN_CUTOFF_HZ, FILTER_NYQUIST_RATIO * self._sample_rate_hz)
        if math.isfinite(cutoff_hz):
            fc = max(MIN_CUTOFF_HZ, min(max_hz, cutoff_hz))
        else:
            fc = self._config.cutoff_hz
        if abs(fc - self._config.cutoff_hz) > 1.0e-9:
            self._config.cutoff_hz = fc
            self._recompute_coeffs()

    def set_mode(self, mode: FilterMode) -> None:
        """Change filter output mode without resetting integrator state."""
        if not isinstance(mode, FilterMode):
            raise SynthError.out_of_range("mode", "expected FilterMode")
        self._config.mode = mode

    def _recompute_coeffs(self) -> None:
        g = math.tan(_PI * self._config.cutoff_hz / self._sample_rate_hz)
        k = 2.0 * (1.0 - self._config.resonance)
        a1 = 1.0 / (1.0 + g * (g + k))
        a2 = g * a1
        a3 = g * a2
        self._g = flush_coeff(g)
        self._k = flush_coeff(k)
        self._a1 = flush_coeff(a1)
        self._a2 = flush_coeff(a2)
        self._a3 = flush_coeff(a3)

    def total_energy_sq(self) -> float:
        """Return stored Lyapunov state energy ``ic1eq^2 + ic2eq^2``."""
        return finalize_energy_sq(self._ic1eq * self._ic1eq + self._ic2eq * self._ic2eq)

    def process_sample(self, x: float) -> float:
        """Process a single sample with ``tanh`` input saturation and FTZ flushing."""
        x_in = safe_tanh_scaled(x, self._config.drive)
        v3 = x_in - self._ic2eq
        v1 = self._a1 * self._ic1eq + self._a2 * v3
        v2 = self._ic2eq + self._a2 * self._ic1eq + self._a3 * v3

        self._ic1eq = flush_denormal(2.0 * v1 - self._ic1eq)
        self._ic2eq = flush_denormal(2.0 * v2 - self._ic2eq)

        mode = self._config.mode
        if mode is FilterMode.LOWPASS:
            y = v2
        elif mode is FilterMode.BANDPASS:
            y = v1
        elif mode is FilterMode.HIGHPASS:
            y = x_in - self._k * v1 - v2
        else:
            y = x_in - self._k * v1
        return flush_denormal(y)

    def process_block(self, input_buf: object, output: object) -> None:
        """Process ``input_buf`` into ``output`` transactionally."""
        frames = validate_mutable_mono_list(output, "output")
        samples = validate_readonly_sequence(input_buf, "input")
        if len(samples) != frames:
            raise SynthError.shape_mismatch(
                f"input len {len(samples)} != output len {frames}"
            )
        if frames == 0:
            return
        staged = self.clone()
        out = [staged.process_sample(x) for x in samples]
        self._ic1eq = staged._ic1eq
        self._ic2eq = staged._ic2eq
        output[:] = out

    def process_block_in_place(self, buf: object) -> None:
        """Process ``buf`` in-place transactionally."""
        frames = validate_mutable_mono_list(buf, "buf")
        samples = validate_readonly_sequence(buf, "buf")
        if frames == 0:
            return
        staged = self.clone()
        out = [staged.process_sample(x) for x in samples]
        self._ic1eq = staged._ic1eq
        self._ic2eq = staged._ic2eq
        buf[:] = out


@dataclass
class LadderFilterConfig:
    """Configuration for ``LadderFilter`` (24 dB/oct 4-pole ZDF resonant ladder)."""

    mode: FilterMode = FilterMode.LOWPASS
    cutoff_hz: float = 1_000.0
    resonance: float = 0.25
    drive: float = 1.0


def _validate_ladder_config(config: object, sr: float) -> LadderFilterConfig:
    if not isinstance(config, LadderFilterConfig):
        raise SynthError.out_of_range("config", "expected LadderFilterConfig")
    if not isinstance(config.mode, FilterMode):
        raise SynthError.out_of_range("mode", "expected FilterMode")
    fc = validate_filter_cutoff(config.cutoff_hz, sr)
    res = validate_range("resonance", config.resonance, 0.0, MAX_LADDER_RESONANCE)
    drv = validate_range("drive", config.drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE)
    return LadderFilterConfig(mode=config.mode, cutoff_hz=fc, resonance=res, drive=drv)


class LadderFilter:
    """24 dB/oct 4-Pole Zero-Delay-Feedback Nonlinear Ladder Filter."""

    __slots__ = (
        "_big_g",
        "_config",
        "_g",
        "_h",
        "_k",
        "_s",
        "_sample_rate_hz",
    )

    def __init__(self, sample_rate_hz: float, config: LadderFilterConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        cfg = _validate_ladder_config(config, sr)
        self._sample_rate_hz: float = sr
        self._config: LadderFilterConfig = cfg
        self._g: float = 0.0
        self._big_g: float = 0.0
        self._h: float = 0.0
        self._k: float = 0.0
        self._s: list[float] = [0.0, 0.0, 0.0, 0.0]
        self._recompute_coeffs()

    def clone(self) -> LadderFilter:
        """Return an independent copy of this ladder filter."""
        copy = LadderFilter.__new__(LadderFilter)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._config = LadderFilterConfig(
            mode=self._config.mode,
            cutoff_hz=self._config.cutoff_hz,
            resonance=self._config.resonance,
            drive=self._config.drive,
        )
        copy._g = self._g
        copy._big_g = self._big_g
        copy._h = self._h
        copy._k = self._k
        copy._s = list(self._s)
        return copy

    def sample_rate_hz(self) -> float:
        """Return the configured sample rate in Hertz."""
        return self._sample_rate_hz

    def config(self) -> LadderFilterConfig:
        """Return a defensive copy of the ladder filter configuration."""
        return LadderFilterConfig(
            mode=self._config.mode,
            cutoff_hz=self._config.cutoff_hz,
            resonance=self._config.resonance,
            drive=self._config.drive,
        )

    def g_coeff(self) -> float:
        """Return the stored normalized integrator gain ``g``."""
        return self._g

    def reset(self) -> None:
        """Reset all 4 integrator states to zero."""
        self._s = [0.0, 0.0, 0.0, 0.0]

    def set_params(self, cutoff_hz: float, resonance: float, drive: float) -> None:
        """Update cutoff, resonance, and drive transactionally (**CWE-20**)."""
        fc = validate_filter_cutoff(cutoff_hz, self._sample_rate_hz)
        res = validate_range("resonance", resonance, 0.0, MAX_LADDER_RESONANCE)
        drv = validate_range("drive", drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE)
        self._config.cutoff_hz = fc
        self._config.resonance = res
        self._config.drive = drv
        self._recompute_coeffs()

    def set_cutoff(self, cutoff_hz: float) -> None:
        """Update filter cutoff frequency in Hertz (``20.0..=0.45 * sr``)."""
        fc = validate_filter_cutoff(cutoff_hz, self._sample_rate_hz)
        self._config.cutoff_hz = fc
        self._recompute_coeffs()

    def set_cutoff_clamped(self, cutoff_hz: float) -> None:
        """Clamp and update cutoff for per-sample modulation."""
        max_hz = max(MIN_CUTOFF_HZ, FILTER_NYQUIST_RATIO * self._sample_rate_hz)
        if math.isfinite(cutoff_hz):
            fc = max(MIN_CUTOFF_HZ, min(max_hz, cutoff_hz))
        else:
            fc = self._config.cutoff_hz
        if abs(fc - self._config.cutoff_hz) > 1.0e-9:
            self._config.cutoff_hz = fc
            self._recompute_coeffs()

    def set_mode(self, mode: FilterMode) -> None:
        """Change filter output mode without resetting state."""
        if not isinstance(mode, FilterMode):
            raise SynthError.out_of_range("mode", "expected FilterMode")
        self._config.mode = mode

    def _recompute_coeffs(self) -> None:
        g = math.tan(_PI * self._config.cutoff_hz / self._sample_rate_hz)
        h = 1.0 / (1.0 + g)
        big_g = g * h
        k = 4.0 * self._config.resonance
        self._g = flush_coeff(g)
        self._big_g = flush_coeff(big_g)
        self._h = flush_coeff(h)
        self._k = flush_coeff(k)

    def total_energy_sq(self) -> float:
        """Return summed squared state energy ``sum_i s[i]^2``."""
        s = self._s
        return finalize_energy_sq(
            s[0] * s[0] + s[1] * s[1] + s[2] * s[2] + s[3] * s[3]
        )

    def process_sample(self, x: float) -> float:
        """Process a single sample with ``tanh`` nonlinear saturation and FTZ."""
        x_in = safe_tanh_scaled(x, self._config.drive)
        g1 = self._big_g
        g2 = g1 * g1
        g3 = g2 * g1
        g4 = g2 * g2
        s = self._s

        s_sum = self._h * (g3 * s[0] + g2 * s[1] + g1 * s[2] + s[3])
        u0 = (x_in - self._k * s_sum) / (1.0 + self._k * g4)
        u0_sat = 2.0 * safe_tanh(0.5 * u0)

        v1 = (u0_sat - s[0]) * g1
        y1 = v1 + s[0]
        s[0] = flush_denormal(y1 + v1)

        v2 = (y1 - s[1]) * g1
        y2 = v2 + s[1]
        s[1] = flush_denormal(y2 + v2)

        v3 = (y2 - s[2]) * g1
        y3 = v3 + s[2]
        s[2] = flush_denormal(y3 + v3)

        v4 = (y3 - s[3]) * g1
        y4 = v4 + s[3]
        s[3] = flush_denormal(y4 + v4)

        mode = self._config.mode
        if mode is FilterMode.LOWPASS:
            out = y4
        elif mode is FilterMode.HIGHPASS:
            out = u0_sat - 4.0 * y1 + 6.0 * y2 - 4.0 * y3 + y4
        elif mode is FilterMode.BANDPASS:
            out = 4.0 * (y2 - 2.0 * y3 + y4)
        else:
            out = u0_sat - 4.0 * y1 + 8.0 * y2 - 8.0 * y3 + 4.0 * y4
        return flush_denormal(out)

    def process_block(self, input_buf: object, output: object) -> None:
        """Process ``input_buf`` into ``output`` transactionally."""
        frames = validate_mutable_mono_list(output, "output")
        samples = validate_readonly_sequence(input_buf, "input")
        if len(samples) != frames:
            raise SynthError.shape_mismatch(
                f"input len {len(samples)} != output len {frames}"
            )
        if frames == 0:
            return
        staged = self.clone()
        out = [staged.process_sample(x) for x in samples]
        self._s = staged._s
        output[:] = out

    def process_block_in_place(self, buf: object) -> None:
        """Process ``buf`` in-place transactionally."""
        frames = validate_mutable_mono_list(buf, "buf")
        samples = validate_readonly_sequence(buf, "buf")
        if frames == 0:
            return
        staged = self.clone()
        out = [staged.process_sample(x) for x in samples]
        self._s = staged._s
        buf[:] = out
