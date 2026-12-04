"""Validation bounds, error taxonomy, SplitMix64 PRNG, and FTZ helpers (``IND02``).

Every public constructor, setter, and audio-rendering entry point in
``indian_plucked_drone`` routes through these fail-closed validators so hostile
inputs (``NaN``, ``+/-Inf``, booleans, huge integers, zero divisors, oversized
string/mode/block counts, or non-passive bridge coefficients) are rejected
before any allocation or DSP state mutation occurs.
"""

from __future__ import annotations

import math

MIN_SAMPLE_RATE_HZ: float = 8_000.0
"""Minimum supported audio sample rate in Hertz (**CWE-369**)."""

MAX_SAMPLE_RATE_HZ: float = 384_000.0
"""Maximum supported audio sample rate in Hertz (**CWE-400**)."""

MIN_STRING_FREQ_HZ: float = 20.0
"""Minimum supported string fundamental frequency in Hertz (**CWE-400**)."""

MAX_STRING_FREQ_HZ: float = 12_000.0
"""Maximum supported string fundamental frequency in Hertz (**CWE-20**)."""

MAX_TARAF_STRINGS: int = 16
"""Maximum number of sympathetic *taraf* strings per bank (**CWE-400**)."""

MAX_STRINGS: int = 32
"""Maximum total strings in any single instrument (**CWE-400**)."""

MAX_BLOCK_SAMPLES: int = 4_096
"""Maximum samples permitted in a single ``render_block`` call (**CWE-400**)."""

MAX_MODES: int = 32
"""Maximum modal resonances in a ``ModalBodyResonator`` (**CWE-400**)."""

MAX_DELAY_SAMPLES: int = 20_000
"""Hard upper bound on any waveguide circular delay buffer (**CWE-400**)."""

MAX_MEEND_CENTS: float = 700.0
"""Maximum upward *meend* string-pull pitch bend in cents (**CWE-20**)."""

MAX_CONTROL_SECONDS: float = 60.0
"""Maximum duration in seconds for pluck intervals or glide ramps (**CWE-400**)."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""FTZ threshold canonicalizing denormals and ``-0.0`` to ``+0.0`` (**CWE-20**)."""

U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
"""Maximum unsigned 64-bit integer (**CWE-190**)."""

I64_MIN: int = -(1 << 63)
"""Minimum signed 64-bit integer (**CWE-190**)."""

_MAX_INT_FOR_FLOAT: int = 1 << 1020
"""Safe integer magnitude bound preventing ``OverflowError`` on ``float(x)``."""


class IndianInstrumentError(ValueError):
    """Error raised on invalid inputs, resource limits, or numeric failures."""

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
        expected: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.detail = detail
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.expected = expected

    @classmethod
    def non_finite_input(cls, field: str) -> IndianInstrumentError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite floating-point input for '{field}'",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> IndianInstrumentError:
        """Create an ``OutOfRange`` error (**CWE-20 / CWE-190**)."""
        return cls(
            "OutOfRange",
            f"parameter '{field}' out of range: {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def zero_division(cls, field: str) -> IndianInstrumentError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"divisor '{field}' must be non-zero",
            field=field,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> IndianInstrumentError:
        """Create a ``LimitExceeded`` error (**CWE-400**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def empty_input(cls, field: str) -> IndianInstrumentError:
        """Create an ``EmptyInput`` error (**CWE-20**)."""
        return cls(
            "EmptyInput",
            f"input '{field}' must not be empty",
            field=field,
        )

    @classmethod
    def length_mismatch(
        cls, field: str, expected: int, actual: int
    ) -> IndianInstrumentError:
        """Create a ``LengthMismatch`` error (**CWE-20**)."""
        return cls(
            "LengthMismatch",
            f"length mismatch for '{field}': expected {expected}, got {actual}",
            field=field,
            expected=expected,
            actual=actual,
        )

    @classmethod
    def non_finite_output(cls) -> IndianInstrumentError:
        """Create a ``NonFiniteOutput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteOutput",
            "synthesis computation produced non-finite output",
        )


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG (zero external dependencies)."""

    __slots__ = ("_state",)

    def __init__(self, seed: int) -> None:
        """Construct a deterministic generator from unsigned 64-bit ``seed``."""
        self._state: int = validate_u64("seed", seed)

    def next_u64(self) -> int:
        """Generate the next pseudo-random unsigned 64-bit integer."""
        self._state = (self._state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self._state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return (z ^ (z >> 31)) & U64_MAX

    def next_unit(self) -> float:
        """Generate a uniform ``float`` in ``[0.0, 1.0)``."""
        return (self.next_u64() >> 11) / float(1 << 53)

    def next_bipolar(self) -> float:
        """Generate a uniform bipolar ``float`` in ``[-1.0, 1.0)``."""
        return self.next_unit() * 2.0 - 1.0

    def clone(self) -> SplitMix64:
        """Return an independent copy of this PRNG with identical state."""
        dup = SplitMix64.__new__(SplitMix64)
        dup._state = self._state
        return dup


def _flush_denormal_unchecked(x: float) -> float:
    """Canonicalize non-finite values, ``-0.0``, and subnormals to ``+0.0``."""
    if not math.isfinite(x) or x == 0.0 or abs(x) < SUBNORMAL_THRESHOLD:
        return 0.0
    return x


def flush_denormal(x: float) -> float:
    """Flush IEEE 754 subnormals, ``-0.0``, and denormal tails to ``+0.0``.

    Raises ``IndianInstrumentError`` (``NonFiniteOutput``) if ``x`` is non-finite,
    boolean, non-numeric, or an oversized integer.
    """
    if isinstance(x, bool) or not isinstance(x, int | float):
        raise IndianInstrumentError.non_finite_output()
    if isinstance(x, int) and abs(x) > _MAX_INT_FOR_FLOAT:
        raise IndianInstrumentError.non_finite_output()
    fx = float(x)
    if not math.isfinite(fx):
        raise IndianInstrumentError.non_finite_output()
    return _flush_denormal_unchecked(fx)


def _validate_finite_raw(field: str, value: float) -> float:
    """Validate that ``value`` is a finite number without FTZ flushing."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise IndianInstrumentError.non_finite_input(field)
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        raise IndianInstrumentError.non_finite_input(field)
    fx = float(value)
    if not math.isfinite(fx):
        raise IndianInstrumentError.non_finite_input(field)
    return fx


def _clamp_finite(x: float, lo: float, hi: float) -> float:
    """Verify finiteness before clamping to ``[lo, hi]`` and FTZ flushing."""
    if not math.isfinite(x):
        raise IndianInstrumentError.non_finite_output()
    if x < lo:
        clamped = lo
    elif x > hi:
        clamped = hi
    else:
        clamped = x
    return _flush_denormal_unchecked(clamped)


def validate_finite(field: str, value: float) -> float:
    """Reject ``NaN``, ``+/-Inf``, booleans, and huge ints (**CWE-20**)."""
    return _flush_denormal_unchecked(_validate_finite_raw(field, value))


def validate_u64(field: str, value: int) -> int:
    """Validate that ``value`` is an integer in ``[0, U64_MAX]`` (**CWE-190**)."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise IndianInstrumentError.out_of_range(
            field, f"must be an integer in [0, {U64_MAX}]"
        )
    if value < 0 or value > U64_MAX:
        raise IndianInstrumentError.out_of_range(
            field, f"must be in [0, {U64_MAX}], got {value}"
        )
    return value


def validate_int_range(field: str, value: int, min_val: int, max_val: int) -> int:
    """Validate an integer lies within ``[min_val, max_val]`` (**CWE-20**)."""
    if not isinstance(field, str):
        raise IndianInstrumentError.out_of_range(
            "field", "field name must be a string"
        )
    if (
        isinstance(min_val, bool)
        or not isinstance(min_val, int)
        or min_val < I64_MIN
        or min_val > U64_MAX
    ):
        raise IndianInstrumentError.out_of_range(
            field, f"min_val must be an integer in [{I64_MIN}, {U64_MAX}]"
        )
    if (
        isinstance(max_val, bool)
        or not isinstance(max_val, int)
        or max_val < I64_MIN
        or max_val > U64_MAX
    ):
        raise IndianInstrumentError.out_of_range(
            field, f"max_val must be an integer in [{I64_MIN}, {U64_MAX}]"
        )
    if min_val > max_val:
        raise IndianInstrumentError.out_of_range(
            field, f"invalid range [{min_val}, {max_val}]"
        )
    if isinstance(value, bool) or not isinstance(value, int):
        raise IndianInstrumentError.out_of_range(
            field, f"must be an integer in [{min_val}, {max_val}]"
        )
    if value < min_val or value > max_val:
        raise IndianInstrumentError.out_of_range(
            field, f"must be in [{min_val}, {max_val}], got {value}"
        )
    return value


def validate_sample_rate(sample_rate_hz: float) -> float:
    """Validate ``sample_rate_hz`` in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    rate = _validate_finite_raw("sample_rate_hz", sample_rate_hz)
    if rate == 0.0:
        raise IndianInstrumentError.zero_division("sample_rate_hz")
    if rate < MIN_SAMPLE_RATE_HZ or rate > MAX_SAMPLE_RATE_HZ:
        raise IndianInstrumentError.out_of_range(
            "sample_rate_hz",
            f"must be in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}], got {rate}",
        )
    if not math.isfinite(1.0 / rate):
        raise IndianInstrumentError.out_of_range(
            "sample_rate_hz", "reciprocal sample rate is non-finite"
        )
    return rate


def validate_frequency(
    field: str, freq_hz: float, sample_rate_hz: float
) -> float:
    """Validate frequency in ``[MIN_STRING_FREQ_HZ, min(12000, 0.45 * sr)]``."""
    sr = validate_sample_rate(sample_rate_hz)
    f = _validate_finite_raw(field, freq_hz)
    if f == 0.0:
        raise IndianInstrumentError.zero_division(field)
    nyquist_cap = min(sr * 0.45, MAX_STRING_FREQ_HZ)
    if f < MIN_STRING_FREQ_HZ or f > nyquist_cap:
        raise IndianInstrumentError.out_of_range(
            field, f"must be in [{MIN_STRING_FREQ_HZ}, {nyquist_cap}], got {f}"
        )
    return f


def validate_unit_interval(field: str, value: float) -> float:
    """Validate a normalized value in ``[0.0, 1.0]`` before FTZ flushing."""
    v = _validate_finite_raw(field, value)
    if v < 0.0 or v > 1.0:
        raise IndianInstrumentError.out_of_range(
            field, f"must be in [0.0, 1.0], got {v}"
        )
    return _flush_denormal_unchecked(v)


def validate_range(
    field: str, value: float, min_val: float, max_val: float
) -> float:
    """Validate a value in ``[min_val, max_val]`` before FTZ flushing."""
    if not isinstance(field, str):
        raise IndianInstrumentError.out_of_range(
            "field", "field name must be a string"
        )
    min_f = _validate_finite_raw(f"{field}_min", min_val)
    max_f = _validate_finite_raw(f"{field}_max", max_val)
    if min_f > max_f:
        raise IndianInstrumentError.out_of_range(
            field, f"invalid range [{min_f}, {max_f}]"
        )
    v = _validate_finite_raw(field, value)
    if v < min_f or v > max_f:
        raise IndianInstrumentError.out_of_range(
            field, f"must be in [{min_f}, {max_f}], got {v}"
        )
    return _flush_denormal_unchecked(v)


def validate_positive_bounded(
    field: str, value: float, max_val: float
) -> float:
    """Validate a strictly positive value in ``[SUBNORMAL_THRESHOLD, max_val]``."""
    if not isinstance(field, str):
        raise IndianInstrumentError.out_of_range(
            "field", "field name must be a string"
        )
    max_f = _validate_finite_raw(f"{field}_max", max_val)
    if max_f < SUBNORMAL_THRESHOLD:
        raise IndianInstrumentError.out_of_range(
            field, f"invalid ceiling {max_f} < {SUBNORMAL_THRESHOLD:e}"
        )
    v = _validate_finite_raw(field, value)
    if v == 0.0:
        raise IndianInstrumentError.zero_division(field)
    if v < SUBNORMAL_THRESHOLD or v > max_f:
        raise IndianInstrumentError.out_of_range(
            field, f"must be in [{SUBNORMAL_THRESHOLD:e}, {max_f}], got {v:e}"
        )
    return v


def validate_bridge_admittance(k: float) -> float:
    """Validate passive bridge admittance ``|k| < 1.0`` before FTZ flushing."""
    v = _validate_finite_raw("bridge_admittance", k)
    if abs(v) >= 1.0:
        raise IndianInstrumentError.out_of_range(
            "bridge_admittance",
            f"passive coupling requires |k| < 1.0, got {v}",
        )
    return _flush_denormal_unchecked(v)


def validate_meend_cents(cents: float) -> float:
    """Validate upward *meend* pitch bend in ``[0.0, MAX_MEEND_CENTS]``."""
    return validate_range("meend_cents", cents, 0.0, MAX_MEEND_CENTS)


def validate_block_len(length: int) -> None:
    """Validate ``render_block`` length ``0 <= length <= MAX_BLOCK_SAMPLES``."""
    if isinstance(length, bool) or not isinstance(length, int) or length < 0:
        raise IndianInstrumentError.out_of_range(
            "block_len", "block length must be a non-negative integer"
        )
    if length > MAX_BLOCK_SAMPLES:
        raise IndianInstrumentError.limit_exceeded(
            "MAX_BLOCK_SAMPLES", length, MAX_BLOCK_SAMPLES
        )


def validate_taraf_count(count: int) -> None:
    """Validate sympathetic string count ``0 <= count <= MAX_TARAF_STRINGS``."""
    if isinstance(count, bool) or not isinstance(count, int) or count < 0:
        raise IndianInstrumentError.out_of_range(
            "taraf_count", "taraf count must be a non-negative integer"
        )
    if count > MAX_TARAF_STRINGS:
        raise IndianInstrumentError.limit_exceeded(
            "MAX_TARAF_STRINGS", count, MAX_TARAF_STRINGS
        )


def validate_string_count(field: str, count: int) -> None:
    """Validate a non-empty string count in ``1..=MAX_STRINGS`` (**CWE-400**)."""
    if isinstance(count, bool) or not isinstance(count, int) or count < 0:
        raise IndianInstrumentError.out_of_range(
            field, "string count must be a non-negative integer"
        )
    if count == 0:
        raise IndianInstrumentError.empty_input(field)
    if count > MAX_STRINGS:
        raise IndianInstrumentError.limit_exceeded("MAX_STRINGS", count, MAX_STRINGS)


def validate_mode_count(count: int) -> None:
    """Validate modal body count ``0 <= count <= MAX_MODES`` (**CWE-400**)."""
    if isinstance(count, bool) or not isinstance(count, int) or count < 0:
        raise IndianInstrumentError.out_of_range(
            "mode_count", "mode count must be a non-negative integer"
        )
    if count > MAX_MODES:
        raise IndianInstrumentError.limit_exceeded("MAX_MODES", count, MAX_MODES)


def validate_output_list(output: object) -> int:
    """Validate ``output`` is a mutable ``list`` within ``MAX_BLOCK_SAMPLES``."""
    if not isinstance(output, list):
        raise IndianInstrumentError.out_of_range(
            "output", "output must be a mutable list"
        )
    n = len(output)
    validate_block_len(n)
    return n
