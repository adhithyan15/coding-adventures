"""Zero-CVE bounds, numeric hygiene, shared ``WorkBudget``, Jury pole checks,
and Warrant exact-domain validators for ``audio_mastering_fx`` (``AUD05``).

This module establishes the defensive boundary for every mastering processor:

- **Structural Limits (CWE-400)**: Hard caps on channels (``1..=16``), input
  frames (``<= 1,048,576``), sample rates (``8,000..=384,000 Hz``), sample
  amplitude (``1.0e6``), impulse response length (``960,000``), FFT partitions
  (``512``), and total CPU work (``MAX_WORK_BUDGET = 268,435,456``).
- **Numeric Hygiene (CWE-20 / CWE-369)**: Explicit rejection of ``bool`` where
  numbers are expected, ``NaN``/``±Inf`` rejection, zero-divisor rejection, and
  Flush-to-Zero (FTZ) canonicalization of subnormals (``|x| < 1e-30``) and
  negative zero (``-0.0``) to canonical ``+0.0``.
- **Filter Stability**: Jury stability triangle plus exact discrete pole
  radius ``|p| < 1.0`` verification before any biquad or all-pass section is
  accepted.
- **Transactional Write-Back**: Multi-channel in-place mutation validates
  ``MutableSequence`` upfront and performs atomic staged write-back with full
  rollback on ``TypeError`` or ``ValueError``.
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
MAX_WORK_BUDGET: int = 268_435_456
SUBNORMAL_THRESHOLD: float = 1.0e-30
NYQUIST_GUARD_RATIO: float = 0.45
MIN_GAIN_DB: float = -144.0

MIN_CONVOLVER_BLOCK_SIZE: int = 64
MAX_CONVOLVER_BLOCK_SIZE: int = 4_096
MAX_IR_SAMPLES: int = 960_000
MAX_PARTITIONS: int = 512
MAX_FFT_SIZE: int = 2 * MAX_CONVOLVER_BLOCK_SIZE
_U64_MAX: int = (1 << 64) - 1


class MasteringError(ValueError):
    """Closed error taxonomy for ``audio_mastering_fx`` (``AUD05``)."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        detail: str | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_value: int | None = None,
        requested: int | None = None,
        remaining: int | None = None,
        source: str | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.detail = detail
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.requested = requested
        self.remaining = remaining
        self.source = source

    @classmethod
    def non_finite_input(cls, field: str) -> MasteringError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite input (NaN/Inf) for '{field}'",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> MasteringError:
        """Create an ``OutOfRange`` error (**CWE-20**)."""
        return cls(
            "OutOfRange",
            f"parameter '{field}' out of range: {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def zero_division(cls, field: str) -> MasteringError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"zero divisor rejected for '{field}'",
            field=field,
        )

    @classmethod
    def zero_dimension(cls, field: str) -> MasteringError:
        """Create a ``ZeroDimension`` error (**CWE-20 / CWE-369**)."""
        return cls(
            "ZeroDimension",
            f"zero dimension rejected for '{field}'",
            field=field,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> MasteringError:
        """Create a ``LimitExceeded`` error (**CWE-400**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def checked_overflow(cls, field: str) -> MasteringError:
        """Create a ``CheckedOverflow`` error (**CWE-190**)."""
        return cls(
            "CheckedOverflow",
            f"checked integer overflow computing '{field}'",
            field=field,
        )

    @classmethod
    def work_budget_exceeded(
        cls, requested: int, remaining: int, limit: int
    ) -> MasteringError:
        """Create a ``WorkBudgetExceeded`` error (**CWE-400**)."""
        return cls(
            "WorkBudgetExceeded",
            (
                f"work budget exceeded: requested {requested} "
                f"with {remaining} remaining (limit {limit})"
            ),
            requested=requested,
            remaining=remaining,
            max_value=limit,
        )

    @classmethod
    def unstable_filter(cls, detail: str) -> MasteringError:
        """Create an ``UnstableFilter`` error (**CWE-20**)."""
        return cls(
            "UnstableFilter",
            f"filter failed pole stability check: {detail}",
            detail=detail,
        )

    @classmethod
    def shape_mismatch(cls, detail: str) -> MasteringError:
        """Create a ``ShapeMismatch`` error."""
        return cls(
            "ShapeMismatch",
            f"audio buffer shape mismatch: {detail}",
            detail=detail,
        )

    @classmethod
    def non_finite_output(cls) -> MasteringError:
        """Create a ``NonFiniteOutput`` error (**CWE-20**)."""
        return cls("NonFiniteOutput", "DSP output became non-finite")

    @classmethod
    def upstream_error(cls, source: str) -> MasteringError:
        """Create an ``UpstreamError`` error."""
        return cls(
            "UpstreamError",
            f"upstream DSP error: {source}",
            source=source,
        )


class WorkBudget:
    """Explicit deterministic CPU work budget (**CWE-400**).

    Charged upfront on ``channels * frames`` and incrementally inside every
    inner DSP loop, band, and convolution partition. Once exhausted,
    ``_remaining`` is zeroed before raising ``WorkBudgetExceeded`` and spent
    units are never rolled back.
    """

    __slots__ = ("_remaining", "_limit")

    def __init__(self, limit: int = MAX_WORK_BUDGET) -> None:
        lim = validate_int_no_bool("limit", limit)
        if lim < 0:
            raise MasteringError.out_of_range(
                "limit", "work budget limit must be >= 0"
            )
        capped = min(lim, MAX_WORK_BUDGET)
        self._remaining: int = capped
        self._limit: int = capped

    @classmethod
    def default_max(cls) -> WorkBudget:
        """Create a ``WorkBudget`` initialized to ``MAX_WORK_BUDGET``."""
        return cls(MAX_WORK_BUDGET)

    def remaining(self) -> int:
        """Remaining unspent work units."""
        return self._remaining

    def limit(self) -> int:
        """Configured work budget ceiling."""
        return self._limit

    def used(self) -> int:
        """Total work units consumed so far."""
        return max(0, self._limit - self._remaining)

    def clone(self) -> WorkBudget:
        """Return an independent copy of this budget snapshot."""
        copy = WorkBudget(self._limit)
        copy._remaining = self._remaining
        return copy

    def charge(self, units: int) -> None:
        """Charge ``units`` against remaining budget, zeroing on exhaustion."""
        u = validate_int_no_bool("units", units)
        if u < 0:
            raise MasteringError.out_of_range(
                "units", "work budget units must be >= 0"
            )
        if u > self._remaining:
            rem = self._remaining
            self._remaining = 0
            raise MasteringError.work_budget_exceeded(u, rem, self._limit)
        self._remaining -= u

    def fail_exhausted(self, requested: int) -> None:
        """Zero remaining budget and raise ``WorkBudgetExceeded``."""
        req = validate_int_no_bool("requested", requested)
        rem = self._remaining
        self._remaining = 0
        raise MasteringError.work_budget_exceeded(req, rem, self._limit)


def validate_int_no_bool(field: str, value: object) -> int:
    """Validate an integer while rejecting ``bool`` (since ``bool <: int``)."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise MasteringError.out_of_range(
            field, f"must be an integer, got {type(value).__name__}"
        )
    return value


def _to_float_reject_bool(field: str, value: object) -> float:
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise MasteringError.non_finite_input(field)
    try:
        fx = float(value)
    except OverflowError as exc:
        raise MasteringError.non_finite_input(field) from exc
    if not math.isfinite(fx):
        raise MasteringError.non_finite_input(field)
    return fx


def flush_denormal_unchecked(x: object) -> float:
    """Flush ``-0.0`` and magnitudes ``< SUBNORMAL_THRESHOLD`` to ``+0.0``."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        raise MasteringError.non_finite_input("x")
    try:
        fx = float(x)
    except OverflowError:
        return 0.0
    if not math.isfinite(fx) or fx == 0.0 or abs(fx) < SUBNORMAL_THRESHOLD:
        return 0.0
    return fx


def canonicalize_sample(x: object) -> float:
    """Canonicalize an output scalar, rejecting non-finite and ``> 1.0e6``."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        raise MasteringError.non_finite_output()
    try:
        fx = float(x)
    except OverflowError as exc:
        raise MasteringError.non_finite_output() from exc
    if not math.isfinite(fx):
        raise MasteringError.non_finite_output()
    if abs(fx) > MAX_SAMPLE_AMPLITUDE:
        raise MasteringError.out_of_range(
            "output_sample",
            f"output sample magnitude |{fx}| exceeds "
            f"MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})",
        )
    return flush_denormal_unchecked(fx)


def validate_finite(field: str, value: object) -> float:
    """Reject ``bool``, non-numeric values, ``NaN``, and ``±Inf`` (**CWE-20**)."""
    return _to_float_reject_bool(field, value)


def validate_sample(value: object) -> float:
    """Validate finite input sample ``|x| <= MAX_SAMPLE_AMPLITUDE`` and FTZ."""
    v = _to_float_reject_bool("sample", value)
    if abs(v) > MAX_SAMPLE_AMPLITUDE:
        raise MasteringError.out_of_range(
            "sample",
            f"sample magnitude |{v}| exceeds "
            f"MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})",
        )
    return flush_denormal_unchecked(v)


def validate_range(
    field: str, value: object, lo: float, hi: float
) -> float:
    """Validate a finite scalar within ``[lo, hi]`` and flush subnormals."""
    v = validate_finite(field, value)
    if v < lo or v > hi:
        raise MasteringError.out_of_range(
            field, f"must be in [{lo}, {hi}], got {v}"
        )
    return flush_denormal_unchecked(v)


def validate_positive_nonzero(
    field: str, value: object, lo: float, hi: float
) -> float:
    """Validate a strictly positive divisor parameter.

    Magnitudes below ``SUBNORMAL_THRESHOLD`` flush to ``0.0`` and fail with
    ``ZeroDivision`` before range bounds are checked (**CWE-369**).
    """
    v = flush_denormal_unchecked(validate_finite(field, value))
    if v == 0.0:
        raise MasteringError.zero_division(field)
    if v < lo or v > hi:
        raise MasteringError.out_of_range(
            field, f"must be in [{lo}, {hi}], got {v}"
        )
    return v


def validate_sample_rate(sample_rate_hz: object) -> float:
    """Validate sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    sr = validate_positive_nonzero(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )
    if not math.isfinite(1.0 / sr):
        raise MasteringError.out_of_range(
            "sample_rate_hz", "reciprocal sample rate is non-finite"
        )
    return sr


def validate_channels(channels: object) -> int:
    """Validate channel count in ``[MIN_CHANNELS, MAX_CHANNELS]``."""
    ch = validate_int_no_bool("channels", channels)
    if ch < 0:
        raise MasteringError.out_of_range("channels", "must be >= 1")
    if ch == 0:
        raise MasteringError.zero_dimension("channels")
    if ch > MAX_CHANNELS:
        raise MasteringError.limit_exceeded("MAX_CHANNELS", ch, MAX_CHANNELS)
    return ch


def begin_block_budget(
    channels: int, frames: int, estimated_inner_units: int = 0
) -> WorkBudget:
    """Validate upfront ``channels * frames + estimated_inner_units`` budget."""
    ch = validate_int_no_bool("channels", channels)
    fr = validate_int_no_bool("frames", frames)
    est = validate_int_no_bool("estimated_inner_units", estimated_inner_units)
    if ch < 0 or fr < 0 or est < 0:
        raise MasteringError.out_of_range("work_budget", "must be >= 0")
    upfront = ch * fr
    if upfront > _U64_MAX:
        raise MasteringError.checked_overflow("channels * frames")
    total_est = upfront + est
    if total_est > _U64_MAX:
        raise MasteringError.checked_overflow("work_budget")
    if total_est > MAX_WORK_BUDGET:
        raise MasteringError.work_budget_exceeded(
            total_est, MAX_WORK_BUDGET, MAX_WORK_BUDGET
        )
    budget = WorkBudget.default_max()
    budget.charge(upfront)
    return budget


def validate_sequence_bounds(
    samples: object,
    field: str,
    max_len: int = MAX_INPUT_FRAMES,
    limit_name: str = "MAX_INPUT_FRAMES",
) -> Sequence[float]:
    """Validate sequence type and ``len <= max_len`` before materializing."""
    if isinstance(samples, (str, bytes, bytearray, memoryview)) or not isinstance(
        samples, Sequence
    ):
        raise MasteringError.shape_mismatch(
            f"{field} must be a sequence of floats"
        )
    n = len(samples)
    if n > max_len:
        raise MasteringError.limit_exceeded(limit_name, n, max_len)
    return samples


def validate_mutable_sequence_bounds(
    samples: object, field: str
) -> MutableSequence[float]:
    """Validate ``MutableSequence`` type and ``len <= MAX_INPUT_FRAMES`` upfront."""
    if isinstance(samples, (str, bytes, bytearray, memoryview)) or not isinstance(
        samples, MutableSequence
    ):
        raise MasteringError.shape_mismatch(
            f"{field} must be a mutable sequence of floats"
        )
    n = len(samples)
    if n > MAX_INPUT_FRAMES:
        raise MasteringError.limit_exceeded(
            "MAX_INPUT_FRAMES", n, MAX_INPUT_FRAMES
        )
    return samples


def validate_mutable_block_shape(
    expected_channels: int, channels: object
) -> int:
    """Validate mutable multi-channel block shape in ``O(C)`` time."""
    if isinstance(channels, (str, bytes, bytearray, memoryview)) or not isinstance(
        channels, Sequence
    ):
        raise MasteringError.shape_mismatch("channels must be a sequence")
    if len(channels) != expected_channels:
        raise MasteringError.shape_mismatch(
            f"expected {expected_channels} channels, got {len(channels)}"
        )
    for idx, ch in enumerate(channels):
        validate_mutable_sequence_bounds(ch, f"channels[{idx}]")
    frames = len(channels[0]) if expected_channels > 0 else 0
    for idx, ch in enumerate(channels):
        if len(ch) != frames:
            raise MasteringError.shape_mismatch(
                f"channel {idx} length {len(ch)} does not match "
                f"channel 0 length {frames}"
            )
    return frames


def validate_mutable_block_samples(channels: Sequence[Sequence[float]]) -> None:
    """Validate finiteness and ``|x| <= MAX_SAMPLE_AMPLITUDE`` for all samples."""
    for ch in channels:
        for sample in ch:
            validate_sample(sample)


def validate_readonly_block_shape(
    expected_channels: int | None,
    expected_frames: int | None,
    channels: object,
) -> tuple[int, int]:
    """Validate read-only multi-channel block shape in ``O(C)`` time."""
    if isinstance(channels, (str, bytes, bytearray, memoryview)) or not isinstance(
        channels, Sequence
    ):
        raise MasteringError.shape_mismatch("channels must be a sequence")
    ch_count = validate_channels(len(channels))
    if expected_channels is not None and ch_count != expected_channels:
        raise MasteringError.shape_mismatch(
            f"expected {expected_channels} channels, got {ch_count}"
        )
    for idx, ch in enumerate(channels):
        validate_sequence_bounds(ch, f"channels[{idx}]")
    frames = len(channels[0]) if ch_count > 0 else 0
    if expected_frames is not None and frames != expected_frames:
        raise MasteringError.shape_mismatch(
            f"expected {expected_frames} frames, got {frames}"
        )
    for idx, ch in enumerate(channels):
        if len(ch) != frames:
            raise MasteringError.shape_mismatch(
                f"channel {idx} length {len(ch)} does not match "
                f"channel 0 length {frames}"
            )
    return ch_count, frames


def validate_readonly_block_samples(channels: Sequence[Sequence[float]]) -> None:
    """Validate finiteness and ``|x| <= MAX_SAMPLE_AMPLITUDE`` on read-only data."""
    for ch in channels:
        for sample in ch:
            validate_sample(sample)


def write_back_inplace(
    samples: MutableSequence[float], staged: Sequence[float]
) -> None:
    """Atomically write ``staged`` into ``samples``, rolling back on failure."""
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
        raise MasteringError.shape_mismatch(
            "target sequence does not support float item assignment"
        ) from exc


def write_back_block_inplace(
    channels: Sequence[MutableSequence[float]], staged_out: Sequence[Sequence[float]]
) -> None:
    """Atomically write all staged channel buffers back with full rollback."""
    num_ch = len(channels)
    backups = [
        [channels[c][i] for i in range(len(staged_out[c]))]
        for c in range(num_ch)
    ]
    written_ch = 0
    try:
        for c in range(num_ch):
            write_back_inplace(channels[c], staged_out[c])
            written_ch = c + 1
    except MasteringError:
        for c in range(written_ch):
            for i, val in enumerate(backups[c]):
                channels[c][i] = val
        raise


def verify_biquad_poles(a1: object, a2: object) -> float:
    """Verify Jury stability triangle and exact pole radius ``< 1.0``.

    For denominator ``1 + a1 * z^-1 + a2 * z^-2``:
    - Jury conditions: ``|a2| < 1``, ``1 + a1 + a2 > 0``, ``1 - a1 + a2 > 0``.
    - Pole radius: ``sqrt(a2)`` for complex conjugate pairs, else
      ``(|a1| + sqrt(a1^2 - 4*a2)) / 2``.
    """
    if isinstance(a1, bool) or not isinstance(a1, int | float):
        raise MasteringError.unstable_filter("non-numeric denominator a1")
    if isinstance(a2, bool) or not isinstance(a2, int | float):
        raise MasteringError.unstable_filter("non-numeric denominator a2")
    try:
        a1f = float(a1)
        a2f = float(a2)
    except OverflowError as exc:
        raise MasteringError.unstable_filter(
            "denominator coefficient overflow"
        ) from exc
    if not math.isfinite(a1f) or not math.isfinite(a2f):
        raise MasteringError.unstable_filter(
            "non-finite denominator coefficients"
        )
    if abs(a2f) >= 1.0 or (1.0 + a1f + a2f) <= 0.0 or (1.0 - a1f + a2f) <= 0.0:
        raise MasteringError.unstable_filter(
            f"Jury stability triangle violated (a1={a1f}, a2={a2f})"
        )
    disc = a1f * a1f - 4.0 * a2f
    if disc < 0.0:
        if a2f < 0.0:
            raise MasteringError.unstable_filter(
                "negative a2 with negative discriminant"
            )
        max_radius = math.sqrt(a2f)
    else:
        max_radius = (abs(a1f) + math.sqrt(disc)) * 0.5
    if not math.isfinite(max_radius) or max_radius >= 1.0:
        raise MasteringError.unstable_filter(f"pole radius {max_radius} >= 1.0")
    return max_radius


@dataclass(frozen=True, slots=True)
class BiquadCoeffs:
    """Normalized DFII-T 2nd-order biquad coefficients (``a0 = 1.0``)."""

    b0: float
    b1: float
    b2: float
    a1: float
    a2: float
    max_pole_radius: float

    def __post_init__(self) -> None:
        b0 = flush_denormal_unchecked(validate_finite("b0", self.b0))
        b1 = flush_denormal_unchecked(validate_finite("b1", self.b1))
        b2 = flush_denormal_unchecked(validate_finite("b2", self.b2))
        a1 = flush_denormal_unchecked(validate_finite("a1", self.a1))
        a2 = flush_denormal_unchecked(validate_finite("a2", self.a2))
        mpr = validate_finite("max_pole_radius", self.max_pole_radius)
        actual_r = verify_biquad_poles(a1, a2)
        if mpr < 0.0 or mpr >= 1.0:
            raise MasteringError.unstable_filter(
                f"pole radius {mpr} out of [0.0, 1.0)"
            )
        object.__setattr__(self, "b0", b0)
        object.__setattr__(self, "b1", b1)
        object.__setattr__(self, "b2", b2)
        object.__setattr__(self, "a1", a1)
        object.__setattr__(self, "a2", a2)
        object.__setattr__(self, "max_pole_radius", max(actual_r, mpr))


class BiquadState:
    """Per-channel DFII-T 2nd-order biquad delay state."""

    __slots__ = ("z1", "z2")

    def __init__(self) -> None:
        self.z1: float = 0.0
        self.z2: float = 0.0

    def reset(self) -> None:
        """Clear filter delay state."""
        self.z1 = 0.0
        self.z2 = 0.0

    def clone(self) -> BiquadState:
        """Return an independent copy of this filter state."""
        st = BiquadState()
        st.z1 = self.z1
        st.z2 = self.z2
        return st

    def process(self, c: BiquadCoeffs, x: float) -> float:
        """Filter one sample via Direct Form II Transposed."""
        if not isinstance(c, BiquadCoeffs):
            raise MasteringError.out_of_range("c", "must be a BiquadCoeffs")
        xf = _to_float_reject_bool("x", x)
        out = c.b0 * xf + self.z1
        next_z1 = c.b1 * xf - c.a1 * out + self.z2
        next_z2 = c.b2 * xf - c.a2 * out
        if (
            not math.isfinite(out)
            or not math.isfinite(next_z1)
            or not math.isfinite(next_z2)
        ):
            raise MasteringError.non_finite_output()
        self.z1 = flush_denormal_unchecked(next_z1)
        self.z2 = flush_denormal_unchecked(next_z2)
        return flush_denormal_unchecked(out)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, BiquadState):
            return NotImplemented
        return self.z1 == other.z1 and self.z2 == other.z2


def db_to_linear(db: object) -> float:
    """Convert finite decibels to linear amplitude ``10^(db / 20)``."""
    d = validate_finite("db", db)
    try:
        lin = math.pow(10.0, d / 20.0)
    except OverflowError as exc:
        raise MasteringError.out_of_range(
            "db", f"linear conversion overflowed for {d} dB"
        ) from exc
    if not math.isfinite(lin):
        raise MasteringError.out_of_range(
            "db", f"linear conversion overflowed for {d} dB"
        )
    return flush_denormal_unchecked(lin)


def linear_to_db_floored(amp: object) -> float:
    """Convert linear amplitude to dBFS floored at ``MIN_GAIN_DB`` (``-144.0``)."""
    fx = _to_float_reject_bool("amp", amp)
    if fx <= 0.0:
        return MIN_GAIN_DB
    db = 20.0 * math.log10(fx)
    if not math.isfinite(db):
        raise MasteringError.non_finite_output()
    return flush_denormal_unchecked(max(db, MIN_GAIN_DB))


def time_constant_coeff(ms: float, sample_rate_hz: float) -> float:
    """Compute exponential smoothing coeff ``exp(-1 / (ms * 0.001 * fs))``."""
    samples = (ms * 0.001) * sample_rate_hz
    if samples <= 0.0 or not math.isfinite(samples):
        return 0.0
    c = math.exp(-1.0 / samples)
    return min(1.0, max(0.0, c))


def ms_to_samples(
    field: str, ms: float, max_ms: float, sample_rate_hz: float
) -> int:
    """Convert validated milliseconds in ``[0.0, max_ms]`` to discrete frames."""
    validated_ms = validate_range(field, ms, 0.0, max_ms)
    rate = validate_sample_rate(sample_rate_hz)
    if validated_ms == 0.0:
        return 0
    raw = (validated_ms * 0.001) * rate
    if not math.isfinite(raw) or raw < 0.0:
        raise MasteringError.checked_overflow(field)
    return int(round(raw))


# ---- Warrant v1 exact-domain validators (audio-mastering-fx.warrant) -------


def validate_input_frames(frames: object) -> int:
    """Warrant exact-domain ``validate_input_frames(frames)`` check."""
    f = validate_int_no_bool("frames", frames)
    if f < 0:
        raise MasteringError.out_of_range("frames", "must be >= 0")
    if f > MAX_INPUT_FRAMES:
        raise MasteringError.limit_exceeded(
            "MAX_INPUT_FRAMES", f, MAX_INPUT_FRAMES
        )
    return f


def validate_work_budget(ch: object, frames: object, ops: object) -> int:
    """Warrant exact-domain ``validate_work_budget(ch, frames, ops)`` check."""
    c = validate_int_no_bool("ch", ch)
    f = validate_int_no_bool("frames", frames)
    o = validate_int_no_bool("ops", ops)
    if c < 0 or f < 0 or o < 0:
        raise MasteringError.out_of_range("work_budget", "must be >= 0")
    if c == 0:
        raise MasteringError.zero_dimension("channels")
    if c > MAX_CHANNELS:
        raise MasteringError.limit_exceeded("MAX_CHANNELS", c, MAX_CHANNELS)
    if f > MAX_INPUT_FRAMES:
        raise MasteringError.limit_exceeded(
            "MAX_INPUT_FRAMES", f, MAX_INPUT_FRAMES
        )
    samples = c * f
    if samples > _U64_MAX:
        raise MasteringError.checked_overflow("channels * frames")
    total = samples * o
    if total > _U64_MAX:
        raise MasteringError.checked_overflow("work_total")
    if total > MAX_WORK_BUDGET:
        raise MasteringError.work_budget_exceeded(
            total, MAX_WORK_BUDGET, MAX_WORK_BUDGET
        )
    return total


def validate_convolver_bounds(ir_len: object, block_size: object) -> bool:
    """Warrant exact-domain ``validate_convolver_bounds(ir_len, block_size)`` check."""
    ir = validate_int_no_bool("ir_len", ir_len)
    b = validate_int_no_bool("block_size", block_size)
    if ir < 0 or b < 0:
        raise MasteringError.out_of_range("convolver", "must be >= 0")
    if ir == 0:
        raise MasteringError.zero_dimension("ir_len")
    if ir > MAX_IR_SAMPLES:
        raise MasteringError.limit_exceeded("MAX_IR_SAMPLES", ir, MAX_IR_SAMPLES)
    if b not in (64, 128, 256, 512, 1_024, 2_048, 4_096):
        raise MasteringError.out_of_range(
            "block_size",
            f"block_size must be a power of two in [64, 4096], got {b}",
        )
    if ir > MAX_PARTITIONS * b:
        parts = (ir + b - 1) // b
        raise MasteringError.limit_exceeded("MAX_PARTITIONS", parts, MAX_PARTITIONS)
    return True


def validate_crossovers_hz(
    f0: object, f1: object, f2: object, max_hz: object
) -> bool:
    """Warrant exact-domain ``validate_crossovers_hz(f0, f1, f2, max_hz)`` check."""
    v0 = validate_int_no_bool("f0", f0)
    v1 = validate_int_no_bool("f1", f1)
    v2 = validate_int_no_bool("f2", f2)
    vm = validate_int_no_bool("max_hz", max_hz)
    if v0 < 0 or v1 < 0 or v2 < 0 or vm < 0:
        raise MasteringError.out_of_range("crossover_hz", "must be >= 0")
    if v0 < 20 or v2 > vm:
        raise MasteringError.out_of_range(
            "crossover_hz", f"crossovers [{v0}, {v1}, {v2}] out of [20, {vm}]"
        )
    if v0 >= v1 or v1 >= v2:
        raise MasteringError.out_of_range(
            "crossover_hz", f"crossovers [{v0}, {v1}, {v2}] not strictly ascending"
        )
    return True


def validate_graphic_gain_cdb(gain_cdb: object) -> int:
    """Warrant exact-domain ``validate_graphic_gain_cdb(gain_cdb)`` check."""
    g = validate_int_no_bool("gain_cdb", gain_cdb)
    if g < -1_800 or g > 1_800:
        raise MasteringError.out_of_range(
            "gain_cdb", f"must be in [-1800, 1800], got {g}"
        )
    return g


def validate_multiband_ratio_centi(ratio_centi: object) -> int:
    """Warrant exact-domain ``validate_multiband_ratio_centi(ratio_centi)`` check."""
    r = validate_int_no_bool("ratio_centi", ratio_centi)
    if r < 0:
        raise MasteringError.out_of_range("ratio_centi", "must be >= 0")
    if r == 0:
        raise MasteringError.zero_division("ratio_centi")
    if r < 100 or r > 2_000:
        raise MasteringError.out_of_range(
            "ratio_centi", f"must be in [100, 2000], got {r}"
        )
    return r


def validate_duck_db_centi(duck_cdb: object) -> int:
    """Warrant exact-domain ``validate_duck_db_centi(duck_cdb)`` check."""
    d = validate_int_no_bool("duck_cdb", duck_cdb)
    if d < 0 or d > 4_800:
        raise MasteringError.out_of_range(
            "duck_cdb", f"must be in [0, 4800], got {d}"
        )
    return d


def validate_ms_width_milli(width_milli: object) -> int:
    """Warrant exact-domain ``validate_ms_width_milli(width_milli)`` check."""
    w = validate_int_no_bool("width_milli", width_milli)
    if w < 0 or w > 2_000:
        raise MasteringError.out_of_range(
            "width_milli", f"must be in [0, 2000], got {w}"
        )
    return w


def validate_wet_dry_milli(wet_milli: object) -> int:
    """Warrant exact-domain ``validate_wet_dry_milli(wet_milli)`` check."""
    w = validate_int_no_bool("wet_milli", wet_milli)
    if w < 0 or w > 1_000:
        raise MasteringError.out_of_range(
            "wet_milli", f"must be in [0, 1000], got {w}"
        )
    return w
