"""Validation bounds, error taxonomy, and real-time audio numeric hygiene (`IND04`).

Every constructor, setter, parser, and synthesis entry point routes through
these helpers so hostile inputs (``NaN``, ``+/-Inf``, booleans, huge integers,
subnormals, ``-0.0``, oversized blocks or *Bol* scripts, unstable poles
``|p| >= 1``, and over-budget mode counts) fail closed before mutating state
or allocating buffers.
"""

from __future__ import annotations

import math

MIN_SAMPLE_RATE_HZ: float = 8_000.0
"""Minimum supported sample rate in Hertz (**CWE-369 / CWE-20**)."""

MAX_SAMPLE_RATE_HZ: float = 384_000.0
"""Maximum supported sample rate in Hertz (**CWE-400**)."""

MIN_FREQ_HZ: float = 20.0
"""Minimum playable or derived modal frequency in Hertz."""

MAX_FREQ_HZ: float = 20_000.0
"""Absolute upper fundamental/modal frequency cap in Hertz."""

MAX_MODES: int = 32
"""Maximum number of coupled modal resonators in a modal bank (**CWE-400**)."""

MAX_BLOCK_SAMPLES: int = 4_096
"""Maximum number of samples processed per ``render_block`` call (**CWE-400**)."""

MAX_BOL_BYTES: int = 16_384
"""Maximum input byte length accepted by the *Bol* parser (**CWE-400**)."""

MAX_BOL_TOKENS: int = 2_048
"""Maximum parsed *Bol* tokens in a single sequence (**CWE-400**)."""

MAX_SUBDIV: int = 16
"""Max subdivision count inside a beat or ``[...]`` group (**CWE-400 / CWE-369**)."""

MAX_GROUP_DEPTH: int = 4
"""Max iterative bracket nesting depth in *Bol* parser (**CWE-674 / CWE-400**)."""

MIN_TEMPO_BPM: float = 20.0
"""Minimum *Tala* tempo in beats per minute (**CWE-369**)."""

MAX_TEMPO_BPM: float = 400.0
"""Maximum *Tala* tempo in beats per minute (**CWE-400**)."""

MAX_DECAY_SECONDS: float = 30.0
"""Maximum modal decay time constant in seconds."""

MAX_BEND_CENTS: float = 2_400.0
"""Maximum continuous heel-pressure / *gumki* pitch bend in cents (+/- 2 octaves)."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-zero (FTZ) magnitude threshold (**CWE-20**)."""

MAX_POLE_RADIUS: float = 0.9999
"""Strict passive modal pole-radius ceiling (``|p| <= MAX_POLE_RADIUS < 1.0``)."""

MAX_COUPLING: float = 0.98
"""Strict passive Helmholtz / head coupling ceiling (``|k| <= MAX_COUPLING < 1.0``)."""

U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
"""Maximum unsigned 64-bit integer bound (**CWE-190**)."""

_MAX_INT_FOR_FLOAT: int = 1 << 1020


class PercussionError(ValueError):
    """Error raised by ``indian_percussion`` on invalid inputs, syntax, or limits."""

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
        position: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.detail = detail
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.position = position

    @classmethod
    def non_finite_input(cls, field: str) -> PercussionError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite floating-point input for '{field}'",
            field=field,
        )

    @classmethod
    def subnormal_input(cls, field: str) -> PercussionError:
        """Create a ``SubnormalInput`` error (**CWE-20**)."""
        return cls(
            "SubnormalInput",
            f"subnormal positive input for '{field}' below {SUBNORMAL_THRESHOLD:e}",
            field=field,
        )

    @classmethod
    def zero_division(cls, field: str) -> PercussionError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"divisor '{field}' must be non-zero",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> PercussionError:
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
    ) -> PercussionError:
        """Create a ``LimitExceeded`` error (**CWE-400**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def syntax_error(cls, position: int, detail: str) -> PercussionError:
        """Create a ``SyntaxError`` error (**CWE-20**)."""
        return cls(
            "SyntaxError",
            f"bol syntax error at byte {position}: {detail}",
            position=position,
            detail=detail,
        )

    @classmethod
    def invalid_configuration(cls, detail: str) -> PercussionError:
        """Create an ``InvalidConfiguration`` error (**CWE-20**)."""
        return cls(
            "InvalidConfiguration",
            f"invalid configuration: {detail}",
            detail=detail,
        )

    @classmethod
    def non_finite_output(cls) -> PercussionError:
        """Create a ``NonFiniteOutput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteOutput",
            "percussion DSP stage produced non-finite output",
        )


def flush_denormal_unchecked(x: float) -> float:
    """Canonicalize finite subnormals and ``-0.0`` to ``+0.0``."""
    if not math.isfinite(x) or x == 0.0 or abs(x) < SUBNORMAL_THRESHOLD:
        return 0.0
    return x


def flush_denormal(x: float) -> float:
    """Flush IEEE 754 subnormals and ``-0.0`` to ``+0.0``; fail closed on non-finite."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        raise PercussionError.non_finite_output()
    if isinstance(x, int) and abs(x) > _MAX_INT_FOR_FLOAT:
        raise PercussionError.non_finite_output()
    fx = float(x)
    if not math.isfinite(fx):
        raise PercussionError.non_finite_output()
    return flush_denormal_unchecked(fx)


def validate_finite(field: str, value: float) -> float:
    """Reject ``bool``, huge ``int``, ``NaN``, and ``+/-Inf`` inputs (**CWE-20**)."""
    if not isinstance(field, str):
        raise PercussionError.out_of_range("field", "field name must be a string")
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise PercussionError.non_finite_input(field)
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        raise PercussionError.non_finite_input(field)
    fv = float(value)
    if not math.isfinite(fv):
        raise PercussionError.non_finite_input(field)
    return fv


def validate_u64(field: str, value: int) -> int:
    """Validate an integer lies within unsigned 64-bit bounds ``[0, U64_MAX]``."""
    if not isinstance(field, str):
        raise PercussionError.out_of_range("field", "field name must be a string")
    if isinstance(value, bool) or not isinstance(value, int):
        raise PercussionError.out_of_range(field, "must be an integer in [0, u64::MAX]")
    if value < 0 or value > U64_MAX:
        raise PercussionError.out_of_range(
            field, f"must be in [0, {U64_MAX}], got {value}"
        )
    return value


def validate_positive_range_finite(
    field: str, value: float, min_val: float, max_val: float
) -> float:
    """Validate a strictly positive float in ``[min_val, max_val]``."""
    if not isinstance(field, str):
        raise PercussionError.out_of_range("field", "field name must be a string")
    min_f = validate_finite(f"{field}_min", min_val)
    max_f = validate_finite(f"{field}_max", max_val)
    if min_f > max_f:
        raise PercussionError.out_of_range(
            field, f"invalid range [{min_f}, {max_f}]"
        )
    if max_f < SUBNORMAL_THRESHOLD:
        raise PercussionError.out_of_range(
            field, f"invalid ceiling {max_f} < {SUBNORMAL_THRESHOLD:e}"
        )
    v = validate_finite(field, value)
    if v == 0.0:
        raise PercussionError.zero_division(field)
    if v < 0.0:
        raise PercussionError.out_of_range(
            field, f"must be positive in [{min_f}, {max_f}], got {v}"
        )
    if v < SUBNORMAL_THRESHOLD:
        raise PercussionError.subnormal_input(field)
    if v < min_f or v > max_f:
        raise PercussionError.out_of_range(
            field, f"must be in [{min_f}, {max_f}], got {v}"
        )
    return flush_denormal_unchecked(v)


def validate_range_finite(
    field: str, value: float, min_val: float, max_val: float
) -> float:
    """Validate a finite float in ``[min_val, max_val]`` and flush subnormals."""
    if not isinstance(field, str):
        raise PercussionError.out_of_range("field", "field name must be a string")
    min_f = validate_finite(f"{field}_min", min_val)
    max_f = validate_finite(f"{field}_max", max_val)
    if min_f > max_f:
        raise PercussionError.out_of_range(
            field, f"invalid range [{min_f}, {max_f}]"
        )
    v = validate_finite(field, value)
    if v < min_f or v > max_f:
        raise PercussionError.out_of_range(
            field, f"must be in [{min_f}, {max_f}], got {v}"
        )
    canon = flush_denormal_unchecked(v)
    if canon < min_f or canon > max_f:
        raise PercussionError.subnormal_input(field)
    return canon


def validate_unit(field: str, value: float) -> float:
    """Validate a normalized ``[0.0, 1.0]`` parameter with FTZ canonicalization."""
    return validate_range_finite(field, value, 0.0, 1.0)


def validate_sample_rate(sample_rate_hz: float) -> float:
    """Validate ``sample_rate_hz`` in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    return validate_positive_range_finite(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )


def validate_tempo_bpm(tempo_bpm: float) -> float:
    """Validate ``tempo_bpm`` in ``[MIN_TEMPO_BPM, MAX_TEMPO_BPM]``."""
    return validate_positive_range_finite(
        "tempo_bpm", tempo_bpm, MIN_TEMPO_BPM, MAX_TEMPO_BPM
    )


def max_derived_freq_hz(sample_rate_hz: float) -> float:
    """Return upper derived modal frequency ceiling ``min(sr * 0.45, MAX_FREQ_HZ)``."""
    sr = validate_sample_rate(sample_rate_hz)
    return min(sr * 0.45, MAX_FREQ_HZ)


def validate_frequency_hz(
    field: str, freq_hz: float, sample_rate_hz: float
) -> float:
    """Validate input frequency in ``[MIN_FREQ_HZ, min(sr * 0.45, MAX_FREQ_HZ)]``."""
    sr = validate_sample_rate(sample_rate_hz)
    upper = max_derived_freq_hz(sr)
    return validate_positive_range_finite(field, freq_hz, MIN_FREQ_HZ, upper)


def clamp_derived_freq_hz(freq_hz: float, sample_rate_hz: float) -> float:
    """Clamp derived frequency into ``[MIN_FREQ_HZ, min(sr * 0.45, MAX_FREQ_HZ)]``."""
    sr = validate_sample_rate(sample_rate_hz)
    f = validate_finite("freq_hz", freq_hz)
    upper = max(max_derived_freq_hz(sr), MIN_FREQ_HZ)
    if f < MIN_FREQ_HZ:
        return MIN_FREQ_HZ
    if f > upper:
        return upper
    return f


def validate_block_len(length: int) -> None:
    """Validate a block buffer length against ``MAX_BLOCK_SAMPLES`` (**CWE-400**)."""
    if isinstance(length, bool) or not isinstance(length, int) or length < 0:
        raise PercussionError.out_of_range(
            "block_len", "block length must be a non-negative integer"
        )
    if length > MAX_BLOCK_SAMPLES:
        raise PercussionError.limit_exceeded(
            "MAX_BLOCK_SAMPLES", length, MAX_BLOCK_SAMPLES
        )


def validate_mode_count(count: int) -> int:
    """Validate a modal resonator count in ``1..=MAX_MODES``."""
    if isinstance(count, bool) or not isinstance(count, int):
        raise PercussionError.out_of_range(
            "mode_count", "mode count must be an integer"
        )
    if count <= 0:
        raise PercussionError.out_of_range("mode_count", "must be >= 1")
    if count > MAX_MODES:
        raise PercussionError.limit_exceeded("MAX_MODES", count, MAX_MODES)
    return count


def validate_pole_radius(field: str, pole: float) -> float:
    """Validate a passive modal pole radius ``|p| <= MAX_POLE_RADIUS < 1.0``."""
    p = validate_finite(field, pole)
    if abs(p) >= 1.0 or abs(p) > MAX_POLE_RADIUS:
        raise PercussionError.out_of_range(
            field,
            f"pole magnitude must be <= {MAX_POLE_RADIUS} (< 1.0), got {p}",
        )
    return flush_denormal_unchecked(p)


def validate_coupling(field: str, k: float) -> float:
    """Validate passive Helmholtz/head coupling ``|k| <= MAX_COUPLING < 1.0``."""
    v = validate_finite(field, k)
    if abs(v) >= 1.0 or abs(v) > MAX_COUPLING:
        raise PercussionError.out_of_range(
            field,
            f"coupling magnitude must be <= {MAX_COUPLING} (< 1.0), got {v}",
        )
    return flush_denormal_unchecked(v)


def cents_to_ratio(cents: float) -> float:
    """Convert cents offset into ``2^(cents / 1200)``, failing on non-finite."""
    c = validate_range_finite("cents", cents, -12_000.0, 12_000.0)
    ratio = 2.0 ** (c / 1_200.0)
    if not math.isfinite(ratio):
        raise PercussionError.non_finite_output()
    return ratio


def safe_soft_clip(x: float) -> float:
    """Check finiteness BEFORE ``math.tanh`` so ``NaN``/``Inf`` is never masked."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        raise PercussionError.non_finite_output()
    if isinstance(x, int) and abs(x) > _MAX_INT_FOR_FLOAT:
        raise PercussionError.non_finite_output()
    fx = float(x)
    if not math.isfinite(fx):
        raise PercussionError.non_finite_output()
    y = math.tanh(fx)
    if not math.isfinite(y):
        raise PercussionError.non_finite_output()
    return flush_denormal_unchecked(y)


def clamp_float(value: float, min_val: float, max_val: float) -> float:
    """Clamp a finite float into ``[min_val, max_val]``."""
    if value < min_val:
        return min_val
    if value > max_val:
        return max_val
    return value


def validate_output_list(output: object) -> int:
    """Validate that ``output`` is a mutable ``list`` within ``MAX_BLOCK_SAMPLES``."""
    if not isinstance(output, list):
        raise PercussionError.out_of_range("output", "output must be a mutable list")
    validate_block_len(len(output))
    return len(output)
