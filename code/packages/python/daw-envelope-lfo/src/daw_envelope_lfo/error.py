"""Validation bounds, error taxonomy, and numeric hygiene helpers (`DAW01`).

Every public constructor and setter in ``daw_envelope_lfo`` routes through these
validators so hostile inputs (``NaN``, ``+/-Inf``, huge integers, booleans,
negative durations, out-of-range rates, oversized blocks, and denormal floats)
fail closed before any work or allocation occurs.
"""

from __future__ import annotations

import math
from collections.abc import Sequence

MAX_STAGES: int = 32
"""Maximum number of breakpoints in an ``MsegEnvelope`` (**CWE-400**)."""

MAX_MOD_ROUTES: int = 128
"""Maximum number of modulation routes in a ``ModulationMatrix`` (**CWE-400**)."""

MAX_MOD_NODES: int = 128
"""Maximum number of modulation nodes in a ``ModulationMatrix`` (**CWE-400**)."""

MAX_BLOCK_FRAMES: int = 65_536
"""Maximum number of frames permitted in a single ``process_block`` (**CWE-400**)."""

MAX_SAMPLE_RATE_HZ: float = 384_000.0
"""Maximum supported sample rate in Hertz (**CWE-400**)."""

MIN_SAMPLE_RATE_HZ: float = 1.0
"""Minimum supported sample rate in Hertz (**CWE-369**)."""

MAX_STAGE_SECONDS: float = 3_600.0
"""Maximum duration in seconds for a single stage or smoother (**CWE-190/CWE-400**)."""

MIN_BPM: float = 1.0
"""Minimum supported tempo in BPM (**CWE-369**)."""

MAX_BPM: float = 999.0
"""Maximum supported tempo in BPM (**CWE-400**)."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-zero (FTZ) threshold canonicalizing denormals and ``-0.0`` to ``+0.0``."""

U16_MAX: int = 0xFFFF
U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
_MAX_INT_FOR_FLOAT: int = 1 << 1020


class EnvelopeLfoError(ValueError):
    """Error raised by ``daw_envelope_lfo`` on invalid inputs, limits, or cycles."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        detail: str | None = None,
        index: int | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_value: int | None = None,
        source: int | None = None,
        target: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.detail = detail
        self.index = index
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.source = source
        self.target = target

    @classmethod
    def non_finite_input(cls, field: str) -> EnvelopeLfoError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite floating-point input for '{field}'",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> EnvelopeLfoError:
        """Create an ``OutOfRange`` error (**CWE-20 / CWE-190**)."""
        return cls(
            "OutOfRange",
            f"parameter '{field}' out of range: {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def zero_division(cls, field: str) -> EnvelopeLfoError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"divisor '{field}' must be non-zero",
            field=field,
        )

    @classmethod
    def non_monotonic_time(cls, index: int) -> EnvelopeLfoError:
        """Create a ``NonMonotonicTime`` error (**CWE-20**)."""
        return cls(
            "NonMonotonicTime",
            f"MSEG breakpoint time at index {index} is non-monotonic",
            index=index,
        )

    @classmethod
    def invalid_loop_or_sustain(cls, detail: str) -> EnvelopeLfoError:
        """Create an ``InvalidLoopOrSustain`` error (**CWE-20 / CWE-835**)."""
        return cls(
            "InvalidLoopOrSustain",
            f"invalid MSEG loop/sustain configuration: {detail}",
            detail=detail,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> EnvelopeLfoError:
        """Create a ``LimitExceeded`` error (**CWE-400**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def cycle_detected(cls, source: int, target: int) -> EnvelopeLfoError:
        """Create a ``CycleDetected`` error (**CWE-674 / CWE-835**)."""
        return cls(
            "CycleDetected",
            f"modulation route {source} -> {target} introduces a feedback cycle",
            source=source,
            target=target,
        )

    @classmethod
    def non_finite_output(cls) -> EnvelopeLfoError:
        """Create a ``NonFiniteOutput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteOutput",
            "modulation computation produced non-finite output",
        )


def _flush_denormal_unchecked(x: float) -> float:
    """Canonicalize finite subnormals and ``-0.0`` to ``+0.0``."""
    if not math.isfinite(x) or x == 0.0 or abs(x) < SUBNORMAL_THRESHOLD:
        return 0.0
    return x


def flush_denormal(x: float) -> float:
    """Flush IEEE 754 subnormals, ``-0.0``, and denormal tails to ``+0.0``.

    Raises ``EnvelopeLfoError`` (``NonFiniteOutput``) if ``x`` is non-finite.
    """
    if isinstance(x, bool) or not isinstance(x, int | float):
        raise EnvelopeLfoError.non_finite_output()
    if isinstance(x, int) and abs(x) > _MAX_INT_FOR_FLOAT:
        raise EnvelopeLfoError.non_finite_output()
    fx = float(x)
    if not math.isfinite(fx):
        raise EnvelopeLfoError.non_finite_output()
    return _flush_denormal_unchecked(fx)


def _validate_finite_raw(field: str, value: float) -> float:
    """Validate that ``value`` is a finite number without FTZ flushing."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise EnvelopeLfoError.non_finite_input(field)
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        raise EnvelopeLfoError.non_finite_input(field)
    fx = float(value)
    if not math.isfinite(fx):
        raise EnvelopeLfoError.non_finite_input(field)
    return fx


def validate_finite(field: str, value: float) -> float:
    """Validate finite number and canonicalize ``-0.0``/subnormals to ``+0.0``."""
    return _flush_denormal_unchecked(_validate_finite_raw(field, value))


def validate_int_range(field: str, value: int, min_val: int, max_val: int) -> int:
    """Validate an integer lies within explicit ``[min_val, max_val]`` bounds."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise EnvelopeLfoError.out_of_range(
            field, f"must be an integer in [{min_val}, {max_val}]"
        )
    if value < min_val or value > max_val:
        raise EnvelopeLfoError.out_of_range(
            field, f"must be in [{min_val}, {max_val}], got {value}"
        )
    return value


def validate_sample_rate(sample_rate_hz: float) -> float:
    """Validate ``sample_rate_hz`` in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    rate = _validate_finite_raw("sample_rate_hz", sample_rate_hz)
    if rate == 0.0:
        raise EnvelopeLfoError.zero_division("sample_rate_hz")
    if rate < MIN_SAMPLE_RATE_HZ or rate > MAX_SAMPLE_RATE_HZ:
        raise EnvelopeLfoError.out_of_range(
            "sample_rate_hz",
            f"must be in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}], got {rate}",
        )
    if not math.isfinite(1.0 / rate):
        raise EnvelopeLfoError.out_of_range(
            "sample_rate_hz", "reciprocal sample rate is non-finite"
        )
    return rate


def validate_unit_interval(field: str, value: float) -> float:
    """Validate a normalized parameter in ``[0.0, 1.0]``."""
    v = _validate_finite_raw(field, value)
    if v < 0.0 or v > 1.0:
        raise EnvelopeLfoError.out_of_range(field, f"must be in [0.0, 1.0], got {v}")
    return _flush_denormal_unchecked(v)


def validate_stage_duration(field: str, seconds: float) -> float:
    """Validate a non-negative stage duration in ``[0.0, MAX_STAGE_SECONDS]``."""
    v = _validate_finite_raw(field, seconds)
    if v < 0.0:
        raise EnvelopeLfoError.out_of_range(field, f"must be >= 0.0, got {v}")
    if v > MAX_STAGE_SECONDS:
        raise EnvelopeLfoError.out_of_range(
            field, f"must be <= {MAX_STAGE_SECONDS}, got {v}"
        )
    return _flush_denormal_unchecked(v)


def duration_to_samples(field: str, seconds: float, sample_rate_hz: float) -> int:
    """Convert a validated duration in seconds to a discrete u64 sample count."""
    secs = validate_stage_duration(field, seconds)
    rate = validate_sample_rate(sample_rate_hz)
    if secs == 0.0:
        return 0
    raw = secs * rate
    if not math.isfinite(raw) or raw < 0.0:
        raise EnvelopeLfoError.out_of_range(field, "duration * sample_rate overflowed")
    rounded = round(raw)
    max_samples = round(MAX_STAGE_SECONDS * MAX_SAMPLE_RATE_HZ)
    if rounded > max_samples or rounded > U64_MAX:
        raise EnvelopeLfoError.out_of_range(
            field, "discrete sample count exceeds maximum bound"
        )
    return int(rounded)


def checked_sum_samples(counts: Sequence[int]) -> int:
    """Checked summation of u64 discrete sample counts (**CWE-190**)."""
    if isinstance(counts, str | bytes | bytearray) or not isinstance(
        counts, Sequence
    ):
        raise EnvelopeLfoError.out_of_range(
            "counts", "counts must be a sequence of integers"
        )
    total = 0
    for count in counts:
        c = validate_int_range("sample_count", count, 0, U64_MAX)
        if total + c > U64_MAX:
            raise EnvelopeLfoError.out_of_range(
                "sample_count", "total sample count overflowed u64"
            )
        total += c
    return total


def validate_block_len(length: int) -> None:
    """Validate that a ``process_block`` buffer does not exceed ``MAX_BLOCK_FRAMES``."""
    if isinstance(length, bool) or not isinstance(length, int) or length < 0:
        raise EnvelopeLfoError.out_of_range(
            "block_len", "block length must be a non-negative integer"
        )
    if length > MAX_BLOCK_FRAMES:
        raise EnvelopeLfoError.limit_exceeded(
            "MAX_BLOCK_FRAMES", length, MAX_BLOCK_FRAMES
        )
