"""Security bounds, numeric hygiene, shared ``WorkBudget``, Jury pole
verification, and fail-closed error taxonomy for ``audio_restoration`` (``AUD03``).
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

MIN_CHANNELS: int = 1
MAX_CHANNELS: int = 16
MIN_SAMPLE_RATE_HZ: float = 8_000.0
MAX_SAMPLE_RATE_HZ: float = 384_000.0
MAX_INPUT_FRAMES: int = 1_048_576
MAX_SAMPLE_AMPLITUDE: float = 1.0e6
SUBNORMAL_THRESHOLD: float = 1.0e-30
COLA_NORM_FLOOR: float = 1.0e-3
MIN_FFT_SIZE: int = 64
MAX_FFT_SIZE: int = 8_192
MAX_REDUCTION_DB: float = 48.0
MAX_FREQ_SMOOTHING_BINS: int = 15
MAX_NOISE_STAT_FRAMES: int = 512
MAX_CLICK_RUN: int = 128
MAX_CLICK_WINDOW: int = 65
MAX_CLIP_RUN: int = 128
MIN_CLIP_THRESHOLD: float = 0.1
MAX_CLIP_THRESHOLD: float = 1.0
MAX_HUM_HARMONICS: int = 10
MIN_DEESS_FREQ_HZ: float = 2_000.0
MAX_DEESS_FREQ_HZ: float = 12_000.0
MIN_DEESS_RATIO: float = 1.0
MAX_DEESS_RATIO: float = 20.0
MIN_DC_POLE_R: float = 0.95
MAX_DC_POLE_R: float = 0.9999
MAX_CHAIN_STAGES: int = 16
MAX_WORK_BUDGET: int = 268_435_456
NYQUIST_GUARD_RATIO: float = 0.495


class RestorationError(ValueError):
    """Fail-closed error taxonomy for ``audio_restoration`` (``AUD03``)."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        reason: str | None = None,
        detail: str | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_value: int | None = None,
        context: str | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.detail = detail
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.context = context

    @classmethod
    def non_finite_input(cls, field: str) -> RestorationError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite input (NaN/Inf) for '{field}'",
            field=field,
        )

    @classmethod
    def invalid_parameter(cls, field: str, reason: str) -> RestorationError:
        """Create an ``InvalidParameter`` error (**CWE-20**)."""
        return cls(
            "InvalidParameter",
            f"invalid parameter '{field}': {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def zero_division(cls, field: str) -> RestorationError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"zero divisor rejected for '{field}'",
            field=field,
        )

    @classmethod
    def zero_dimension(cls, field: str) -> RestorationError:
        """Create a ``ZeroDimension`` error (**CWE-20 / CWE-369**)."""
        return cls(
            "ZeroDimension",
            f"zero dimension rejected for '{field}'",
            field=field,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> RestorationError:
        """Create a ``LimitExceeded`` error (**CWE-400 / CWE-407**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> RestorationError:
        """Create an ``ArithmeticOverflow`` error (**CWE-190 / CWE-191**)."""
        return cls(
            "ArithmeticOverflow",
            f"arithmetic overflow during {context}",
            context=context,
        )

    @classmethod
    def unstable_filter(cls, detail: str) -> RestorationError:
        """Create an ``UnstableFilter`` error (**CWE-20**)."""
        return cls(
            "UnstableFilter",
            f"filter failed pole stability check: {detail}",
            detail=detail,
        )

    @classmethod
    def shape_mismatch(cls, detail: str) -> RestorationError:
        """Create a ``ShapeMismatch`` error."""
        return cls(
            "ShapeMismatch",
            f"audio buffer shape mismatch: {detail}",
            detail=detail,
        )

    @classmethod
    def missing_noise_profile(cls) -> RestorationError:
        """Create a ``MissingNoiseProfile`` error."""
        return cls(
            "MissingNoiseProfile",
            "spectral denoiser has no captured noise profile",
        )

    @classmethod
    def non_finite_output(cls) -> RestorationError:
        """Create a ``NonFiniteOutput`` error."""
        return cls("NonFiniteOutput", "DSP computation produced non-finite output")


class WorkBudget:
    """Shared per-call computational work budget (**CWE-400 / CWE-407**)."""

    __slots__ = ("_remaining", "_limit")

    def __init__(self, limit: int = MAX_WORK_BUDGET) -> None:
        if isinstance(limit, bool) or not isinstance(limit, int) or limit < 0:
            raise RestorationError.invalid_parameter(
                "limit", "work budget limit must be a non-negative integer"
            )
        self._remaining = limit
        self._limit = limit

    def remaining(self) -> int:
        """Remaining work units before hitting ``limit``."""
        return self._remaining

    def limit(self) -> int:
        """Maximum budget limit."""
        return self._limit

    def charge(self, units: int) -> None:
        """Charge ``units`` directly; never rolls back on error."""
        u = validate_int_no_bool("units", units)
        if u < 0:
            raise RestorationError.invalid_parameter(
                "units", "work budget units must be >= 0"
            )
        if u > self._remaining:
            used = max(0, self._limit - self._remaining)
            self._remaining = 0
            raise RestorationError.limit_exceeded(
                "MAX_WORK_BUDGET", used + u, self._limit
            )
        self._remaining -= u


def _to_float_reject_bool(field: str, value: object) -> float:
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise RestorationError.non_finite_input(field)
    try:
        fx = float(value)
    except OverflowError as exc:
        raise RestorationError.non_finite_input(field) from exc
    if not math.isfinite(fx):
        raise RestorationError.non_finite_input(field)
    return fx


def validate_int_no_bool(field: str, value: object) -> int:
    """Validate an integer rejecting ``bool``."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise RestorationError.invalid_parameter(
            field, f"must be an integer, got {type(value).__name__}"
        )
    return value


def flush_denormal_unchecked(x: float) -> float:
    """Flush ``-0.0`` and magnitudes ``< SUBNORMAL_THRESHOLD`` to ``+0.0``."""
    if not math.isfinite(x) or x == 0.0 or abs(x) < SUBNORMAL_THRESHOLD:
        return 0.0
    return x


def canonicalize_scalar(field: str, x: object) -> float:
    """Validate finite scalar and canonicalize ``-0.0`` / subnormals to ``+0.0``."""
    fx = _to_float_reject_bool(field, x)
    return flush_denormal_unchecked(fx)


def canonicalize_sample(field: str, x: object) -> float:
    """Validate finite sample within ``MAX_SAMPLE_AMPLITUDE`` and FTZ-flush."""
    fx = _to_float_reject_bool(field, x)
    if abs(fx) > MAX_SAMPLE_AMPLITUDE:
        raise RestorationError.invalid_parameter(
            field, f"|{fx}| exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})"
        )
    return flush_denormal_unchecked(fx)


def validate_finite_range(
    field: str, value: object, lo: float, hi: float
) -> float:
    """Validate a finite scalar within ``[lo, hi]``."""
    fx = _to_float_reject_bool(field, value)
    if fx < lo or fx > hi:
        raise RestorationError.invalid_parameter(
            field, f"{fx} out of range [{lo}, {hi}]"
        )
    return flush_denormal_unchecked(fx)


def validate_positive_nonzero(
    field: str, value: object, lo: float, hi: float
) -> float:
    """Validate a positive non-zero scalar within ``[lo, hi]``."""
    fx = _to_float_reject_bool(field, value)
    if fx == 0.0:
        raise RestorationError.zero_division(field)
    if fx < lo or fx > hi:
        raise RestorationError.invalid_parameter(
            field, f"{fx} out of range [{lo}, {hi}]"
        )
    return fx


def validate_sample_rate(sample_rate_hz: object) -> float:
    """Validate sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    sr = validate_positive_nonzero(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )
    if not math.isfinite(1.0 / sr):
        raise RestorationError.invalid_parameter(
            "sample_rate_hz", "reciprocal sample rate is non-finite"
        )
    return sr


def validate_channels(channels: object) -> int:
    """Validate channel count in ``[MIN_CHANNELS, MAX_CHANNELS]``."""
    ch = validate_int_no_bool("channels", channels)
    if ch < 0:
        raise RestorationError.invalid_parameter("channels", "must be >= 1")
    if ch == 0:
        raise RestorationError.zero_dimension("channels")
    if ch > MAX_CHANNELS:
        raise RestorationError.limit_exceeded("MAX_CHANNELS", ch, MAX_CHANNELS)
    return ch


def validate_sequence_bounds(
    samples: object, field: str
) -> Sequence[float]:
    """Validate sequence type and ``len <= MAX_INPUT_FRAMES`` upfront."""
    if isinstance(samples, (str, bytes, bytearray, memoryview)) or not isinstance(
        samples, Sequence
    ):
        raise RestorationError.shape_mismatch(
            f"{field} must be a sequence of floats"
        )
    if len(samples) > MAX_INPUT_FRAMES:
        raise RestorationError.limit_exceeded(
            "MAX_INPUT_FRAMES", len(samples), MAX_INPUT_FRAMES
        )
    return samples


def validate_mutable_sequence_bounds(
    samples: object, field: str
) -> MutableSequence[float]:
    """Validate mutable sequence type and ``len <= MAX_INPUT_FRAMES`` upfront."""
    if isinstance(samples, (str, bytes, bytearray, memoryview)) or not isinstance(
        samples, MutableSequence
    ):
        raise RestorationError.shape_mismatch(
            f"{field} must be a mutable sequence of floats"
        )
    if len(samples) > MAX_INPUT_FRAMES:
        raise RestorationError.limit_exceeded(
            "MAX_INPUT_FRAMES", len(samples), MAX_INPUT_FRAMES
        )
    return samples


def write_back_inplace(
    samples: MutableSequence[float], staged: Sequence[float]
) -> None:
    """Atomically write ``staged`` into ``samples``, restoring on ``TypeError``."""
    n = len(staged)
    backup = [samples[i] for i in range(n)]
    written = 0
    try:
        for i in range(n):
            samples[i] = staged[i]
            written = i + 1
    except (TypeError, ValueError) as exc:
        for j in range(written):
            samples[j] = backup[j]
        raise RestorationError.shape_mismatch(
            "target sequence does not support float item assignment"
        ) from exc


def validate_mono_samples_with_budget(
    samples: Sequence[float], field: str, budget: WorkBudget
) -> None:
    """Validate mono slice length and samples, charging ``budget`` upfront."""
    seq = validate_sequence_bounds(samples, field)
    budget.charge(len(seq))
    for x in seq:
        canonicalize_sample(field, x)


def validate_mutable_audio_block_with_budget(
    expected_channels: int,
    channels: Sequence[MutableSequence[float]],
    budget: WorkBudget,
) -> int:
    """Validate mutable multi-channel block shape and samples upfront."""
    if isinstance(channels, (str, bytes, bytearray, memoryview)) or not isinstance(
        channels, Sequence
    ):
        raise RestorationError.shape_mismatch("channels must be a sequence")
    if len(channels) != expected_channels:
        raise RestorationError.shape_mismatch(
            f"expected {expected_channels} channels, got {len(channels)}"
        )
    for idx, ch in enumerate(channels):
        validate_mutable_sequence_bounds(ch, f"channels[{idx}]")
    frames = len(channels[0]) if expected_channels > 0 else 0
    for idx, ch in enumerate(channels):
        if len(ch) != frames:
            raise RestorationError.shape_mismatch(
                f"channel {idx} length {len(ch)} != channel 0 length {frames}"
            )
    budget.charge(expected_channels * frames)
    for ch in channels:
        for s in ch:
            canonicalize_sample("sample", s)
    return frames


@dataclass(frozen=True, slots=True)
class BiquadCoeffs:
    """Normalized DFII-T 2nd-order biquad coefficients (``a0 = 1.0``)."""

    b0: float
    b1: float
    b2: float
    a1: float
    a2: float
    max_pole_radius: float


class BiquadState:
    """Per-channel DFII-T filter delay memory."""

    __slots__ = ("z1", "z2")

    def __init__(self) -> None:
        self.z1: float = 0.0
        self.z2: float = 0.0

    def reset(self) -> None:
        """Clear filter delay state."""
        self.z1 = 0.0
        self.z2 = 0.0

    def clone(self) -> BiquadState:
        """Copy delay state."""
        st = BiquadState()
        st.z1 = self.z1
        st.z2 = self.z2
        return st

    def process_sample(self, c: BiquadCoeffs, x: float) -> float:
        """Filter one sample with DFII-T and verify finiteness."""
        out = c.b0 * x + self.z1
        next_z1 = c.b1 * x - c.a1 * out + self.z2
        next_z2 = c.b2 * x - c.a2 * out
        if (
            not math.isfinite(out)
            or not math.isfinite(next_z1)
            or not math.isfinite(next_z2)
        ):
            raise RestorationError.non_finite_output()
        self.z1 = flush_denormal_unchecked(next_z1)
        self.z2 = flush_denormal_unchecked(next_z2)
        return flush_denormal_unchecked(out)


def verify_biquad_poles(a1: float, a2: float) -> float:
    """Verify Jury stability triangle and exact pole radius ``< 1.0``."""
    if not math.isfinite(a1) or not math.isfinite(a2):
        raise RestorationError.unstable_filter(
            "non-finite denominator coefficients"
        )
    if abs(a2) >= 1.0 or (1.0 + a1 + a2) <= 0.0 or (1.0 - a1 + a2) <= 0.0:
        raise RestorationError.unstable_filter(
            f"Jury stability triangle violated (a1={a1}, a2={a2})"
        )
    disc = a1 * a1 - 4.0 * a2
    if disc < 0.0:
        if a2 < 0.0:
            raise RestorationError.unstable_filter(
                "negative a2 with negative discriminant"
            )
        max_radius = math.sqrt(a2)
    else:
        max_radius = (abs(a1) + math.sqrt(disc)) * 0.5
    if not math.isfinite(max_radius) or max_radius >= 1.0:
        raise RestorationError.unstable_filter(f"pole radius {max_radius} >= 1.0")
    return max_radius


def finalize_biquad(
    b0: float, b1: float, b2: float, a0: float, a1: float, a2: float
) -> BiquadCoeffs:
    """Normalize raw RBJ biquad coefficients and prove ``|p| < 1.0``."""
    if not math.isfinite(a0) or a0 == 0.0:
        raise RestorationError.zero_division("a0")
    inv_a0 = 1.0 / a0
    b0n = b0 * inv_a0
    b1n = b1 * inv_a0
    b2n = b2 * inv_a0
    a1n = a1 * inv_a0
    a2n = a2 * inv_a0
    if not (math.isfinite(b0n) and math.isfinite(b1n) and math.isfinite(b2n)):
        raise RestorationError.unstable_filter(
            "non-finite biquad numerator coefficients"
        )
    max_pole_radius = verify_biquad_poles(a1n, a2n)
    return BiquadCoeffs(b0n, b1n, b2n, a1n, a2n, max_pole_radius)


def finish_output_sample(x: float) -> float:
    """Verify finiteness, clamp to ``MAX_SAMPLE_AMPLITUDE``, and FTZ-flush."""
    if not math.isfinite(x):
        raise RestorationError.non_finite_output()
    clamped = max(-MAX_SAMPLE_AMPLITUDE, min(MAX_SAMPLE_AMPLITUDE, x))
    return flush_denormal_unchecked(clamped)


def db_to_linear_clamped(db: float) -> float:
    """Convert decibels to linear gain clamped to ``[0.0, 1.0e6]``."""
    if db <= -160.0:
        return 0.0
    val = 10.0 ** (db / 20.0)
    return max(0.0, min(MAX_SAMPLE_AMPLITUDE, val)) if math.isfinite(val) else 0.0


# ---- Warrant exact-domain validators matching audio-restoration.warrant ------


def validate_sample_rate_int(rate_hz: int) -> int:
    """Warrant exact-domain sample rate check."""
    r = validate_int_no_bool("rate_hz", rate_hz)
    if r == 0:
        raise RestorationError.zero_division("sample_rate_hz")
    if r < 8_000 or r > 384_000:
        raise RestorationError.invalid_parameter(
            "sample_rate_hz", f"{r} out of [8000, 384000]"
        )
    return r


def validate_input_frames(frames: int) -> int:
    """Warrant exact-domain input frame bound check."""
    f = validate_int_no_bool("frames", frames)
    if f < 0:
        raise RestorationError.invalid_parameter("frames", "must be >= 0")
    if f > MAX_INPUT_FRAMES:
        raise RestorationError.limit_exceeded(
            "MAX_INPUT_FRAMES", f, MAX_INPUT_FRAMES
        )
    return f


def validate_fft_size(fft_size: int) -> int:
    """Warrant exact-domain FFT size check."""
    nf = validate_int_no_bool("fft_size", fft_size)
    if nf == 0:
        raise RestorationError.zero_dimension("fft_size")
    if nf > MAX_FFT_SIZE:
        raise RestorationError.limit_exceeded("MAX_FFT_SIZE", nf, MAX_FFT_SIZE)
    if nf < MIN_FFT_SIZE or (nf & (nf - 1)) != 0:
        raise RestorationError.invalid_parameter(
            "fft_size", f"{nf} must be power of two in [64, {MAX_FFT_SIZE}]"
        )
    return nf


def validate_reduction_cdb(cdb: int) -> int:
    """Warrant exact-domain centi-dB reduction check (``[0, 4800]``)."""
    v = validate_int_no_bool("cdb", cdb)
    if v < 0 or v > 4_800:
        raise RestorationError.invalid_parameter(
            "reduction_cdb", f"{v} out of [0, 4800]"
        )
    return v


def validate_freq_smoothing(bins: int) -> int:
    """Warrant exact-domain frequency smoothing radius check (``[0, 15]``)."""
    b = validate_int_no_bool("bins", bins)
    if b < 0:
        raise RestorationError.invalid_parameter("bins", "must be >= 0")
    if b > MAX_FREQ_SMOOTHING_BINS:
        raise RestorationError.limit_exceeded(
            "MAX_FREQ_SMOOTHING_BINS", b, MAX_FREQ_SMOOTHING_BINS
        )
    return b


def validate_click_run(run_len: int) -> int:
    """Warrant exact-domain click run length check (``[1, 128]``)."""
    rl = validate_int_no_bool("run_len", run_len)
    if rl <= 0:
        raise RestorationError.zero_dimension("run_len")
    if rl > MAX_CLICK_RUN:
        raise RestorationError.limit_exceeded("MAX_CLICK_RUN", rl, MAX_CLICK_RUN)
    return rl


def validate_clip_run(run_len: int) -> int:
    """Warrant exact-domain clip run length check (``[1, 128]``)."""
    rl = validate_int_no_bool("run_len", run_len)
    if rl <= 0:
        raise RestorationError.zero_dimension("run_len")
    if rl > MAX_CLIP_RUN:
        raise RestorationError.limit_exceeded("MAX_CLIP_RUN", rl, MAX_CLIP_RUN)
    return rl


def validate_clip_threshold_milli(thresh_milli: int) -> int:
    """Warrant exact-domain clip threshold milli-unit check (``[100, 1000]``)."""
    tm = validate_int_no_bool("thresh_milli", thresh_milli)
    if tm < 100 or tm > 1_000:
        raise RestorationError.invalid_parameter(
            "thresh_milli", f"{tm} out of [100, 1000]"
        )
    return tm


def validate_hum_harmonics(harmonics: int) -> int:
    """Warrant exact-domain hum harmonic count check (``[1, 10]``)."""
    h = validate_int_no_bool("harmonics", harmonics)
    if h <= 0:
        raise RestorationError.zero_dimension("harmonics")
    if h > MAX_HUM_HARMONICS:
        raise RestorationError.limit_exceeded(
            "MAX_HUM_HARMONICS", h, MAX_HUM_HARMONICS
        )
    return h


def validate_deess_freq_hz(freq_hz: int, rate_hz: int) -> int:
    """Warrant exact-domain de-esser frequency & Nyquist check."""
    f = validate_int_no_bool("freq_hz", freq_hz)
    r = validate_int_no_bool("rate_hz", rate_hz)
    if r == 0:
        raise RestorationError.zero_division("rate_hz")
    if r < 8_000 or r > 384_000:
        raise RestorationError.invalid_parameter(
            "rate_hz", f"{r} out of [8000, 384000]"
        )
    if f < 2_000 or f > 12_000 or f * 1000 >= 495 * r:
        raise RestorationError.invalid_parameter(
            "freq_hz", f"{f} out of range or violates Nyquist guard for {r} Hz"
        )
    return f


def validate_deess_ratio_centi(ratio_centi: int) -> int:
    """Warrant exact-domain de-esser centi-ratio check (``[100, 2000]``)."""
    rc = validate_int_no_bool("ratio_centi", ratio_centi)
    if rc == 0:
        raise RestorationError.zero_division("ratio_centi")
    if rc < 100 or rc > 2_000:
        raise RestorationError.invalid_parameter(
            "ratio_centi", f"{rc} out of [100, 2000]"
        )
    return rc


def validate_dc_pole_bps(r_bps: int) -> int:
    """Warrant exact-domain DC pole bps check (``[9500, 9999]``)."""
    rb = validate_int_no_bool("r_bps", r_bps)
    if rb < 9_500 or rb > 9_999:
        raise RestorationError.invalid_parameter(
            "r_bps", f"{rb} out of [9500, 9999]"
        )
    return rb


def charge_work_budget(remaining: int, units: int) -> int:
    """Warrant pure ``charge_work_budget(remaining, units)`` helper."""
    rem = validate_int_no_bool("remaining", remaining)
    u = validate_int_no_bool("units", units)
    if rem < 0 or u < 0:
        raise RestorationError.invalid_parameter(
            "work_budget", "must be non-negative"
        )
    if u > rem:
        raise RestorationError.limit_exceeded("MAX_WORK_BUDGET", u, rem)
    return rem - u


def flush_subnormal_abs(abs_scaled: int, threshold: int) -> int:
    """Warrant pure ``flush_subnormal_abs(abs_scaled, threshold)`` helper."""
    a = validate_int_no_bool("abs_scaled", abs_scaled)
    t = validate_int_no_bool("threshold", threshold)
    if a < 0 or t < 0:
        raise RestorationError.invalid_parameter(
            "abs_scaled", "must be non-negative"
        )
    return 0 if a < t else a
