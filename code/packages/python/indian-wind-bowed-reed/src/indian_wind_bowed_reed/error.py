"""Validation bounds, error taxonomy, and real-time audio numeric hygiene (`IND03`).

Every constructor, setter, and audio processing entry point routes through these
helpers so hostile inputs (``NaN``, ``+/-Inf``, booleans, huge integers,
subnormals, ``-0.0``, oversized blocks, unstable poles ``|p| >= 1``, and
over-budget voice/string counts) fail closed before mutating state or
allocating buffers.
"""

from __future__ import annotations

import math
from collections.abc import Sequence

MIN_SAMPLE_RATE_HZ: float = 8_000.0
"""Minimum supported sample rate in Hertz (**CWE-369 / CWE-20**)."""

MAX_SAMPLE_RATE_HZ: float = 384_000.0
"""Maximum supported sample rate in Hertz (**CWE-400**)."""

MIN_FREQ_HZ: float = 20.0
"""Minimum playable or derived fundamental frequency in Hertz."""

MAX_FREQ_HZ: float = 20_000.0
"""Absolute upper fundamental/modal frequency cap in Hertz."""

MAX_TARAF_STRINGS: int = 36
"""Maximum number of sympathetic *taraf* strings on a Sarangi (**CWE-400**)."""

MAX_VOICES: int = 32
"""Maximum number of simultaneous polyphonic voices on a Harmonium (**CWE-400**)."""

MAX_BLOCK_SAMPLES: int = 4_096
"""Maximum number of samples processed per ``render_block`` call (**CWE-400**)."""

MAX_FORMANTS: int = 16
"""Maximum number of bandpass resonators in a ``FormantBank`` (**CWE-400**)."""

MAX_MAIN_STRINGS: int = 3
"""Fixed count of main bowed gut strings on a Sarangi (Baaj, Madhyam, Kharaj)."""

MAX_DRONE_STOPS: int = 4
"""Fixed count of drone coupler stops on a Harmonium."""

MAX_DELAY_SAMPLES: int = 24_576
"""Hard upper bound on any pre-allocated waveguide delay line (**CWE-400**)."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-zero (FTZ) magnitude threshold (**CWE-20**)."""

MAX_POLE_RADIUS: float = 0.9999
"""Strict passive pole-radius upper bound (``|p| < 1``)."""

MAX_BRIDGE_COUPLING: float = 0.98
"""Strict passive bridge admittance coupling upper bound (``|k| < 1``)."""

MAX_MEEND_CENTS: float = 2_400.0
"""Maximum continuous *meend* pitch excursion in cents (+/- 2 octaves)."""

MAX_ORNAMENT_CENTS: float = 600.0
"""Maximum *gamaka* / *murki* pitch ornament depth in cents."""

MAX_GLIDE_SECONDS: float = 10.0
"""Maximum *meend* portamento glide duration in seconds."""

MAX_DETUNE_CENTS: float = 50.0
"""Maximum reed-beat detune in cents for Harmonium dual/triple reed banks."""

U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
"""Unsigned 64-bit integer upper bound (**CWE-190**)."""

I64_MIN: int = -(1 << 63)
"""Signed 64-bit integer lower bound (**CWE-190**)."""

_MAX_INT_FOR_FLOAT: int = 1 << 1020


class InstrumentError(ValueError):
    """Error raised by ``indian_wind_bowed_reed`` on invalid inputs or limits."""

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
        index: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.detail = detail
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.index = index

    @classmethod
    def non_finite_input(cls, field: str) -> InstrumentError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite floating-point input for '{field}'",
            field=field,
        )

    @classmethod
    def subnormal_input(cls, field: str) -> InstrumentError:
        """Create a ``SubnormalInput`` error (**CWE-20**)."""
        return cls(
            "SubnormalInput",
            f"subnormal positive input for '{field}' below {SUBNORMAL_THRESHOLD:e}",
            field=field,
        )

    @classmethod
    def zero_division(cls, field: str) -> InstrumentError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"divisor '{field}' must be non-zero",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> InstrumentError:
        """Create an ``OutOfRange`` error (**CWE-20 / CWE-190**)."""
        return cls(
            "OutOfRange",
            f"parameter '{field}' out of range: {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> InstrumentError:
        """Create a ``LimitExceeded`` error (**CWE-400**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def invalid_voice_index(cls, index: int, max_value: int) -> InstrumentError:
        """Create an ``InvalidVoiceIndex`` error (**CWE-20**)."""
        return cls(
            "InvalidVoiceIndex",
            f"voice/slot index {index} out of bounds (max {max_value})",
            index=index,
            max_value=max_value,
        )

    @classmethod
    def invalid_configuration(cls, detail: str) -> InstrumentError:
        """Create an ``InvalidConfiguration`` error (**CWE-20**)."""
        return cls(
            "InvalidConfiguration",
            f"invalid instrument configuration: {detail}",
            detail=detail,
        )

    @classmethod
    def non_finite_output(cls) -> InstrumentError:
        """Create a ``NonFiniteOutput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteOutput",
            "internal DSP stage produced non-finite output",
        )


def _to_finite_float_raw(field: str, value: float) -> float:
    """Validate that ``value`` is a finite number without FTZ flushing."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise InstrumentError.non_finite_input(field)
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        raise InstrumentError.non_finite_input(field)
    fx = float(value)
    if not math.isfinite(fx):
        raise InstrumentError.non_finite_input(field)
    return fx


def _to_finite_float_output(value: float) -> float:
    """Validate an internal DSP float without OverflowError or bool acceptance."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise InstrumentError.non_finite_output()
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        raise InstrumentError.non_finite_output()
    fx = float(value)
    if not math.isfinite(fx):
        raise InstrumentError.non_finite_output()
    return fx


def flush_denormal_unchecked(x: float) -> float:
    """Canonicalize finite ``-0.0`` and ``|x| < SUBNORMAL_THRESHOLD`` to ``+0.0``."""
    if not math.isfinite(x) or x == 0.0 or abs(x) < SUBNORMAL_THRESHOLD:
        return 0.0
    return x


def flush_denormal(x: float) -> float:
    """Flush ``-0.0`` and subnormals to ``+0.0``, failing closed on non-finite input."""
    return flush_denormal_unchecked(_to_finite_float_output(x))


def validate_finite(field: str, value: float) -> float:
    """Reject ``NaN``, ``+/-Inf``, booleans, and oversized ints (**CWE-20**)."""
    return _to_finite_float_raw(field, value)


def validate_positive_finite(field: str, value: float) -> float:
    """Reject non-finite, ``<= 0.0``, and ``< SUBNORMAL_THRESHOLD`` values."""
    v = _to_finite_float_raw(field, value)
    if v < 0.0:
        raise InstrumentError.out_of_range(field, f"must be positive, got {v}")
    if v == 0.0:
        raise InstrumentError.out_of_range(
            field, "must be strictly positive (got 0.0)"
        )
    if v < SUBNORMAL_THRESHOLD:
        raise InstrumentError.subnormal_input(field)
    return v


def validate_positive_range_finite(
    field: str, value: float, min_val: float, max_val: float
) -> float:
    """Validate a strictly positive float in ``[min_val, max_val]``."""
    if not isinstance(field, str):
        raise InstrumentError.out_of_range("field", "field name must be a str")
    min_f = _to_finite_float_raw(f"{field}_min", min_val)
    max_f = _to_finite_float_raw(f"{field}_max", max_val)
    if min_f > max_f:
        raise InstrumentError.out_of_range(field, f"invalid range [{min_f}, {max_f}]")
    v = validate_positive_finite(field, value)
    if v < min_f or v > max_f:
        raise InstrumentError.out_of_range(
            field, f"must be in [{min_f}, {max_f}], got {v}"
        )
    return v


def validate_range_finite(
    field: str, value: float, min_val: float, max_val: float
) -> float:
    """Validate a finite float in ``[min_val, max_val]`` before FTZ flushing."""
    if not isinstance(field, str):
        raise InstrumentError.out_of_range("field", "field name must be a str")
    min_f = _to_finite_float_raw(f"{field}_min", min_val)
    max_f = _to_finite_float_raw(f"{field}_max", max_val)
    if min_f > max_f:
        raise InstrumentError.out_of_range(field, f"invalid range [{min_f}, {max_f}]")
    v = _to_finite_float_raw(field, value)
    if v < min_f or v > max_f:
        raise InstrumentError.out_of_range(
            field, f"must be in [{min_f}, {max_f}], got {v}"
        )
    canon = flush_denormal_unchecked(v)
    if canon < min_f or canon > max_f:
        raise InstrumentError.subnormal_input(field)
    return canon


def validate_int_range(field: str, value: int, min_val: int, max_val: int) -> int:
    """Validate an integer lies within explicit ``[min_val, max_val]`` bounds."""
    if not isinstance(field, str):
        raise InstrumentError.out_of_range("field", "field name must be a str")
    if (
        isinstance(min_val, bool)
        or not isinstance(min_val, int)
        or isinstance(max_val, bool)
        or not isinstance(max_val, int)
        or min_val < I64_MIN
        or max_val > U64_MAX
        or min_val > max_val
    ):
        raise InstrumentError.out_of_range(
            field, f"invalid integer range [{min_val}, {max_val}]"
        )
    if isinstance(value, bool) or not isinstance(value, int):
        raise InstrumentError.out_of_range(
            field, f"must be an integer in [{min_val}, {max_val}]"
        )
    if value < min_val or value > max_val:
        raise InstrumentError.out_of_range(
            field, f"must be in [{min_val}, {max_val}], got {value}"
        )
    return value


def validate_u64(field: str, value: int) -> int:
    """Validate an unsigned 64-bit integer in ``[0, U64_MAX]`` (**CWE-190**)."""
    return validate_int_range(field, value, 0, U64_MAX)


def validate_sequence(field: str, value: object) -> Sequence[object]:
    """Validate that ``value`` is a non-text sequence for defensive copying."""
    if isinstance(value, str | bytes | bytearray | memoryview) or not isinstance(
        value, Sequence
    ):
        raise InstrumentError.out_of_range(field, f"{field} must be a sequence")
    return value


def validate_sample_rate(sample_rate_hz: float) -> float:
    """Validate ``sample_rate_hz`` in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    rate = _to_finite_float_raw("sample_rate_hz", sample_rate_hz)
    if rate == 0.0:
        raise InstrumentError.zero_division("sample_rate_hz")
    if 0.0 < rate < SUBNORMAL_THRESHOLD:
        raise InstrumentError.subnormal_input("sample_rate_hz")
    if rate < MIN_SAMPLE_RATE_HZ or rate > MAX_SAMPLE_RATE_HZ:
        raise InstrumentError.out_of_range(
            "sample_rate_hz",
            f"must be in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}], got {rate}",
        )
    return flush_denormal_unchecked(rate)


def max_derived_freq_hz(sample_rate_hz: float) -> float:
    """Compute the upper frequency ceiling ``min(sr * 0.45, MAX_FREQ_HZ)``."""
    sr = validate_sample_rate(sample_rate_hz)
    return min(sr * 0.45, MAX_FREQ_HZ)


def validate_frequency_hz(
    field: str, freq_hz: float, sample_rate_hz: float
) -> float:
    """Validate frequency in ``[MIN_FREQ_HZ, min(sr * 0.45, MAX_FREQ_HZ)]``."""
    sr = validate_sample_rate(sample_rate_hz)
    upper = max_derived_freq_hz(sr)
    return validate_positive_range_finite(field, freq_hz, MIN_FREQ_HZ, upper)


def clamp_derived_freq_hz(freq_hz: float, sample_rate_hz: float) -> float:
    """Clamp a derived instantaneous frequency to ``[MIN_FREQ_HZ, upper]``."""
    sr = validate_sample_rate(sample_rate_hz)
    f = _to_finite_float_raw("freq_hz", freq_hz)
    upper = max(max_derived_freq_hz(sr), MIN_FREQ_HZ)
    return min(max(f, MIN_FREQ_HZ), upper)


def validate_block_len(length: int) -> None:
    """Validate a block output buffer length against ``MAX_BLOCK_SAMPLES``."""
    if isinstance(length, bool) or not isinstance(length, int) or length < 0:
        raise InstrumentError.out_of_range(
            "block_len", "block length must be a non-negative integer"
        )
    if length > MAX_BLOCK_SAMPLES:
        raise InstrumentError.limit_exceeded(
            "MAX_BLOCK_SAMPLES", length, MAX_BLOCK_SAMPLES
        )


def validate_output_list(output: object) -> int:
    """Validate that ``output`` is a mutable ``list`` within ``MAX_BLOCK_SAMPLES``."""
    if not isinstance(output, list):
        raise InstrumentError.out_of_range("output", "output must be a mutable list")
    n = len(output)
    validate_block_len(n)
    return n


def validate_pole_radius(field: str, pole: float) -> float:
    """Validate a passive filter pole magnitude ``|p| <= MAX_POLE_RADIUS < 1.0``."""
    p = _to_finite_float_raw(field, pole)
    if abs(p) >= 1.0 or abs(p) > MAX_POLE_RADIUS:
        raise InstrumentError.out_of_range(
            field, f"pole magnitude must be <= {MAX_POLE_RADIUS} (< 1.0), got {p}"
        )
    return flush_denormal_unchecked(p)


def validate_non_negative_pole(field: str, pole: float) -> float:
    """Validate a passive non-negative pole ``0.0 <= p <= MAX_POLE_RADIUS``."""
    p = validate_pole_radius(field, pole)
    if p < 0.0:
        raise InstrumentError.out_of_range(field, f"must be >= 0.0, got {p}")
    return p


def validate_bridge_coupling(field: str, k: float) -> float:
    """Validate a passive bridge coupling ``|k| <= MAX_BRIDGE_COUPLING < 1.0``."""
    v = _to_finite_float_raw(field, k)
    if abs(v) >= 1.0 or abs(v) > MAX_BRIDGE_COUPLING:
        raise InstrumentError.out_of_range(
            field,
            f"bridge coupling must be <= {MAX_BRIDGE_COUPLING} (< 1.0), got {v}",
        )
    return flush_denormal_unchecked(v)


def cents_to_ratio(cents: float) -> float:
    """Convert cents offset into frequency multiplier ``2^(cents / 1200)``."""
    c = validate_range_finite("cents", cents, -12_000.0, 12_000.0)
    ratio = math.pow(2.0, c / 1_200.0)
    if not math.isfinite(ratio):
        raise InstrumentError.non_finite_output()
    return ratio


def safe_soft_clip(x: float) -> float:
    """Check finiteness BEFORE applying ``tanh`` soft saturation."""
    fx = _to_finite_float_output(x)
    y = math.tanh(fx)
    if not math.isfinite(y):
        raise InstrumentError.non_finite_output()
    return flush_denormal_unchecked(y)
