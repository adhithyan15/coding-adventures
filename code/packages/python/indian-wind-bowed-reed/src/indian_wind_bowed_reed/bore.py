"""Shared physical waveguide, passive filter, formant bank, PRNG, and
*meend* / *gamaka* / *murki* expression primitives (`IND03`).

All state buffers are pre-allocated at construction time so ``process_sample``
and ``render_block`` perform zero dynamic resizing.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from indian_wind_bowed_reed.error import (
    MAX_DELAY_SAMPLES,
    MAX_FORMANTS,
    MAX_GLIDE_SECONDS,
    MAX_MEEND_CENTS,
    MAX_ORNAMENT_CENTS,
    MAX_POLE_RADIUS,
    U64_MAX,
    InstrumentError,
    _to_finite_float_output,
    cents_to_ratio,
    clamp_derived_freq_hz,
    flush_denormal_unchecked,
    validate_frequency_hz,
    validate_non_negative_pole,
    validate_pole_radius,
    validate_positive_range_finite,
    validate_range_finite,
    validate_sample_rate,
    validate_sequence,
    validate_u64,
)


class SplitMix64:
    """Deterministic SplitMix64 PRNG for breath turbulence and micro-jitter."""

    __slots__ = ("_state",)

    def __init__(self, seed: int) -> None:
        self._state: int = validate_u64("seed", seed)

    def next_u64(self) -> int:
        """Advance and return the next 64-bit pseudo-random integer."""
        self._state = (self._state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self._state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return (z ^ (z >> 31)) & U64_MAX

    def next_unit_f64(self) -> float:
        """Return a deterministic uniform sample in ``[0.0, 1.0)``."""
        return (self.next_u64() >> 11) / float(1 << 53)

    def next_bipolar_f64(self) -> float:
        """Return a deterministic uniform sample in ``[-1.0, 1.0)``."""
        return flush_denormal_unchecked(self.next_unit_f64() * 2.0 - 1.0)


class WaveguideDelay:
    """Pre-allocated circular waveguide delay line with passive interpolation."""

    __slots__ = ("_buffer", "_write_idx", "_max_delay")

    def __init__(self, max_delay_samples: int) -> None:
        if isinstance(max_delay_samples, bool) or not isinstance(
            max_delay_samples, int
        ):
            raise InstrumentError.out_of_range(
                "max_delay_samples", "must be an integer >= 1"
            )
        if max_delay_samples <= 0:
            raise InstrumentError.out_of_range("max_delay_samples", "must be >= 1")
        if max_delay_samples > MAX_DELAY_SAMPLES:
            raise InstrumentError.limit_exceeded(
                "MAX_DELAY_SAMPLES", max_delay_samples, MAX_DELAY_SAMPLES
            )
        length = max_delay_samples + 4
        self._buffer: list[float] = [0.0] * length
        self._write_idx: int = 0
        self._max_delay: int = max_delay_samples

    def max_delay(self) -> int:
        """Return the configured maximum delay length in samples."""
        return self._max_delay

    def reset(self) -> None:
        """Zero all delay-line samples without reallocating."""
        self._buffer[:] = [0.0] * len(self._buffer)
        self._write_idx = 0

    def read_fractional(self, delay_samples: float) -> float:
        """Read a fractional sample ``delay_samples`` behind the write head."""
        d = _to_finite_float_output(delay_samples)
        upper = float(self._max_delay)
        clamped = min(max(d, 1.0), upper)
        int_part = math.floor(clamped)
        frac = clamped - float(int_part)
        buf_len = len(self._buffer)
        idx0 = (self._write_idx + buf_len - int_part) % buf_len
        idx1 = buf_len - 1 if idx0 == 0 else idx0 - 1
        s0 = self._buffer[idx0]
        s1 = self._buffer[idx1]
        out = s0 + frac * (s1 - s0)
        if not math.isfinite(out):
            raise InstrumentError.non_finite_output()
        return flush_denormal_unchecked(out)

    def push(self, sample: float) -> None:
        """Write a finite, FTZ-sanitized sample into the delay line."""
        s = _to_finite_float_output(sample)
        self._buffer[self._write_idx] = flush_denormal_unchecked(s)
        self._write_idx = (self._write_idx + 1) % len(self._buffer)


class OnePoleLoss:
    """Passive, DC-preserving one-pole lowpass / reflection damping filter.

    Difference equation: ``y[n] = (1 - g) * x[n] + g * y[n - 1]`` with
    ``g in [0, MAX_POLE_RADIUS]``.
    """

    __slots__ = ("_g", "_state")

    def __init__(self, g: float) -> None:
        self._g: float = validate_non_negative_pole("damping", g)
        self._state: float = 0.0

    def set_damping(self, g: float) -> None:
        """Update the damping pole transactionally."""
        self._g = validate_non_negative_pole("damping", g)

    def reset(self) -> None:
        """Reset internal filter state."""
        self._state = 0.0

    def process(self, x: float) -> float:
        """Process one sample with FTZ and non-finite guards."""
        fx = _to_finite_float_output(x)
        next_val = (1.0 - self._g) * fx + self._g * self._state
        if not math.isfinite(next_val):
            raise InstrumentError.non_finite_output()
        clean = flush_denormal_unchecked(next_val)
        self._state = clean
        return clean


class DcBlocker:
    """First-order passive DC blocker (``|r| < 1``, ``||H||_inf == 1.0``)."""

    __slots__ = ("_r", "_gain", "_x_prev", "_y_prev")

    def __init__(self, r: float) -> None:
        validated = validate_range_finite("dc_blocker_pole", r, 0.95, MAX_POLE_RADIUS)
        self._r: float = validated
        self._gain: float = 0.5 * (1.0 + validated)
        self._x_prev: float = 0.0
        self._y_prev: float = 0.0

    def reset(self) -> None:
        """Reset filter state."""
        self._x_prev = 0.0
        self._y_prev = 0.0

    def process(self, x: float) -> float:
        """Process one sample with FTZ and non-finite guards."""
        fx = _to_finite_float_output(x)
        y = self._gain * (fx - self._x_prev) + self._r * self._y_prev
        if not math.isfinite(y):
            raise InstrumentError.non_finite_output()
        self._x_prev = flush_denormal_unchecked(fx)
        self._y_prev = flush_denormal_unchecked(y)
        return self._y_prev


@dataclass(slots=True)
class FormantSpec:
    """Configuration for a single formant bandpass resonator."""

    freq_hz: float
    bandwidth_hz: float
    gain: float

    def validate(self, sample_rate_hz: float) -> FormantSpec:
        """Validate and canonicalize all fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        freq_hz = validate_frequency_hz("formant.freq_hz", self.freq_hz, sr)
        bw_upper = min(sr * 0.40, 10_000.0)
        bandwidth_hz = validate_positive_range_finite(
            "formant.bandwidth_hz", self.bandwidth_hz, 5.0, bw_upper
        )
        gain = validate_range_finite("formant.gain", self.gain, 0.0, 4.0)
        return FormantSpec(
            freq_hz=freq_hz, bandwidth_hz=bandwidth_hz, gain=gain
        )


class FormantFilter:
    """Second-order constant-peak bandpass resonator with ``|p| = r < 1``."""

    __slots__ = ("_a1", "_a2", "_b0", "_x1", "_x2", "_y1", "_y2", "_pole_radius")

    def __init__(self, spec: FormantSpec, sample_rate_hz: float) -> None:
        if not isinstance(spec, FormantSpec):
            raise InstrumentError.invalid_configuration(
                "spec must be a FormantSpec"
            )
        clean_spec = spec.validate(sample_rate_hz)
        sr = validate_sample_rate(sample_rate_hz)
        r_raw = math.exp(-math.pi * clean_spec.bandwidth_hz / sr)
        r = validate_pole_radius(
            "formant.pole_radius", min(max(r_raw, 0.0), MAX_POLE_RADIUS)
        )
        w0 = 2.0 * math.pi * clean_spec.freq_hz / sr
        a1 = -2.0 * r * math.cos(w0)
        a2 = r * r
        b0 = clean_spec.gain * (1.0 - r)
        self._a1: float = flush_denormal_unchecked(a1)
        self._a2: float = flush_denormal_unchecked(a2)
        self._b0: float = flush_denormal_unchecked(b0)
        self._x1: float = 0.0
        self._x2: float = 0.0
        self._y1: float = 0.0
        self._y2: float = 0.0
        self._pole_radius: float = r

    def pole_radius(self) -> float:
        """Return the guaranteed passive pole radius ``|p| < 1``."""
        return self._pole_radius

    def reset(self) -> None:
        """Reset resonator delay registers."""
        self._x1 = 0.0
        self._x2 = 0.0
        self._y1 = 0.0
        self._y2 = 0.0

    def process(self, x: float) -> float:
        """Process one sample with FTZ and non-finite checks."""
        fx = _to_finite_float_output(x)
        y = self._b0 * (fx - self._x2) - self._a1 * self._y1 - self._a2 * self._y2
        if not math.isfinite(y):
            raise InstrumentError.non_finite_output()
        self._x2 = self._x1
        self._x1 = flush_denormal_unchecked(fx)
        self._y2 = self._y1
        self._y1 = flush_denormal_unchecked(y)
        return self._y1


class FormantBank:
    """Parallel bank of up to ``MAX_FORMANTS = 16`` passive bandpass resonators."""

    __slots__ = ("_filters", "_norm")

    def __init__(self, specs: object, sample_rate_hz: float) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        seq = validate_sequence("formants", specs)
        if len(seq) > MAX_FORMANTS:
            raise InstrumentError.limit_exceeded(
                "MAX_FORMANTS", len(seq), MAX_FORMANTS
            )
        filters: list[FormantFilter] = []
        for item in seq:
            if not isinstance(item, FormantSpec):
                raise InstrumentError.invalid_configuration(
                    "all formant entries must be FormantSpec instances"
                )
            filters.append(FormantFilter(item, sr))
        self._filters: list[FormantFilter] = filters
        self._norm: float = (
            1.0 / math.sqrt(float(len(filters))) if filters else 0.0
        )

    def __len__(self) -> int:
        return len(self._filters)

    def is_empty(self) -> bool:
        """Return ``True`` when the formant bank contains no filters."""
        return len(self._filters) == 0

    def reset(self) -> None:
        """Reset all filters in the bank without reallocating."""
        for filt in self._filters:
            filt.reset()

    def process(self, x: float) -> float:
        """Process one sample across all resonators scaled by ``1 / sqrt(N)``."""
        fx = _to_finite_float_output(x)
        if not self._filters:
            return 0.0
        total = 0.0
        for filt in self._filters:
            total += filt.process(fx)
        out = total * self._norm
        if not math.isfinite(out):
            raise InstrumentError.non_finite_output()
        return flush_denormal_unchecked(out)


class PitchExpression:
    """Continuous *meend*, *gamaka*, and *murki* pitch expression controller."""

    __slots__ = (
        "_base_freq_hz",
        "_current_cents",
        "_target_cents",
        "_glide_seconds",
        "_glide_coeff",
        "_gamaka_rate_hz",
        "_gamaka_depth_cents",
        "_gamaka_phase",
        "_murki_depth_cents",
        "_murki_total_samples",
        "_murki_elapsed_samples",
        "_sample_rate_hz",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        base_freq_hz: float,
        glide_seconds: float,
        gamaka_rate_hz: float,
        gamaka_depth_cents: float,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        freq = validate_frequency_hz("base_freq_hz", base_freq_hz, sr)
        glide = validate_range_finite(
            "meend_glide_seconds", glide_seconds, 0.0, MAX_GLIDE_SECONDS
        )
        g_rate = validate_range_finite("gamaka_rate_hz", gamaka_rate_hz, 0.0, 30.0)
        g_depth = validate_range_finite(
            "gamaka_depth_cents", gamaka_depth_cents, 0.0, MAX_ORNAMENT_CENTS
        )
        self._base_freq_hz: float = freq
        self._current_cents: float = 0.0
        self._target_cents: float = 0.0
        self._glide_seconds: float = glide
        self._glide_coeff: float = self._compute_glide_coeff(glide, sr)
        self._gamaka_rate_hz: float = g_rate
        self._gamaka_depth_cents: float = g_depth
        self._gamaka_phase: float = 0.0
        self._murki_depth_cents: float = 0.0
        self._murki_total_samples: int = 0
        self._murki_elapsed_samples: int = 0
        self._sample_rate_hz: float = sr

    @staticmethod
    def _compute_glide_coeff(glide_seconds: float, sample_rate_hz: float) -> float:
        if glide_seconds <= 0.0:
            return 0.0
        tau_samples = max(glide_seconds * sample_rate_hz, 1.0)
        return min(max(math.exp(-1.0 / tau_samples), 0.0), MAX_POLE_RADIUS)

    def target_freq_hz(self) -> float:
        """Current target frequency (base + target *meend* cents)."""
        ratio = cents_to_ratio(self._target_cents)
        return clamp_derived_freq_hz(
            self._base_freq_hz * ratio, self._sample_rate_hz
        )

    def current_cents(self) -> float:
        """Current smoothed *meend* offset in cents."""
        return self._current_cents

    def set_meend_cents(self, cents: float) -> None:
        """Set continuous *meend* bend offset in cents."""
        validated = validate_range_finite(
            "meend_cents", cents, -MAX_MEEND_CENTS, MAX_MEEND_CENTS
        )
        self._target_cents = validated

    def set_target_frequency(self, freq_hz: float) -> None:
        """Set target frequency while preserving continuous *meend* trajectory."""
        f = validate_frequency_hz("target_freq_hz", freq_hz, self._sample_rate_hz)
        shift_cents = 1_200.0 * math.log2(self._base_freq_hz / f)
        if not math.isfinite(shift_cents):
            raise InstrumentError.non_finite_output()
        next_current = flush_denormal_unchecked(
            min(max(self._current_cents + shift_cents, -12_000.0), 12_000.0)
        )
        self._base_freq_hz = f
        self._current_cents = next_current
        self._target_cents = 0.0

    def set_glide_seconds(self, seconds: float) -> None:
        """Set *meend* portamento glide time in seconds."""
        validated = validate_range_finite(
            "meend_glide_seconds", seconds, 0.0, MAX_GLIDE_SECONDS
        )
        self._glide_seconds = validated
        self._glide_coeff = self._compute_glide_coeff(
            validated, self._sample_rate_hz
        )

    def set_gamaka(self, rate_hz: float, depth_cents: float) -> None:
        """Configure periodic *gamaka* (*kampita*) pitch oscillation."""
        rate = validate_range_finite("gamaka_rate_hz", rate_hz, 0.0, 30.0)
        depth = validate_range_finite(
            "gamaka_depth_cents", depth_cents, 0.0, MAX_ORNAMENT_CENTS
        )
        self._gamaka_rate_hz = rate
        self._gamaka_depth_cents = depth

    def trigger_murki(self, depth_cents: float, duration_seconds: float) -> None:
        """Trigger a fast ornamental *murki* pitch turn over ``duration_seconds``."""
        depth = validate_range_finite(
            "murki_depth_cents",
            depth_cents,
            -MAX_ORNAMENT_CENTS,
            MAX_ORNAMENT_CENTS,
        )
        dur = validate_positive_range_finite(
            "murki_duration_seconds", duration_seconds, 0.005, 1.0
        )
        total = max(round(dur * self._sample_rate_hz), 1)
        self._murki_depth_cents = depth
        self._murki_total_samples = total
        self._murki_elapsed_samples = 0

    def reset(self) -> None:
        """Reset expression phase and offsets to zero."""
        self._current_cents = 0.0
        self._target_cents = 0.0
        self._gamaka_phase = 0.0
        self._murki_depth_cents = 0.0
        self._murki_total_samples = 0
        self._murki_elapsed_samples = 0

    def next_freq_hz(self) -> float:
        """Advance one sample and return the clamped derived frequency in Hz."""
        if self._glide_coeff == 0.0:
            self._current_cents = self._target_cents
        else:
            nxt = self._target_cents + self._glide_coeff * (
                self._current_cents - self._target_cents
            )
            self._current_cents = flush_denormal_unchecked(nxt)

        if self._gamaka_rate_hz > 0.0 and self._gamaka_depth_cents > 0.0:
            self._gamaka_phase = (
                self._gamaka_phase + self._gamaka_rate_hz / self._sample_rate_hz
            ) % 1.0
            s = math.sin(2.0 * math.pi * self._gamaka_phase)
            gamaka_cents = flush_denormal_unchecked(self._gamaka_depth_cents * s)
        else:
            gamaka_cents = 0.0

        if self._murki_elapsed_samples < self._murki_total_samples:
            u = float(self._murki_elapsed_samples) / float(
                self._murki_total_samples
            )
            self._murki_elapsed_samples += 1
            turn = math.sin(2.0 * math.pi * u) * math.sin(math.pi * u)
            murki_cents = flush_denormal_unchecked(self._murki_depth_cents * turn)
        else:
            murki_cents = 0.0

        total_cents = min(
            max(self._current_cents + gamaka_cents + murki_cents, -12_000.0),
            12_000.0,
        )
        ratio = cents_to_ratio(total_cents)
        return clamp_derived_freq_hz(
            self._base_freq_hz * ratio, self._sample_rate_hz
        )


def _phase_delay_samples(g: float, freq_hz: float, sample_rate_hz: float) -> float:
    """Compute one-pole reflection filter phase delay in samples."""
    if g <= 0.0:
        return 0.0
    w = 2.0 * math.pi * freq_hz / sample_rate_hz
    if w <= 0.0:
        return 0.0
    return math.atan2(g * math.sin(w), 1.0 - g * math.cos(w)) / w
