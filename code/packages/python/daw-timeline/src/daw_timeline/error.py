"""Security bounds, numeric hygiene validators, and fail-closed errors (DAW04).

Every public constructor, configuration setter, and scheduler entry point
validates all inputs into locals before mutating state (transactional
fail-closed atomicity) and enforces:
- CWE-20: Non-finite floats (NaN, +-Inf), subnormal positive inputs (< 1e-30),
  negative-zero -0.0, bool-as-int confusion, OverflowError on huge ints,
  invalid MIDI/MPE ranges, and malformed time signatures are rejected or
  canonicalized.
- CWE-190 / CWE-369: Checked integer bounds (u8/u16/u32/u64/i64) and
  zero-divisor guards everywhere.
- CWE-400: Upfront caps (MAX_TRACKS, MAX_CLIPS, MAX_EVENTS_PER_CLIP,
  MAX_BLOCK_FRAMES, MAX_SCHEDULED_EVENTS, MAX_TEMPO_POINTS).
"""

from __future__ import annotations

import math
from enum import StrEnum

# ---- Structural / Resource Limits (CWE-400) ---------------------------------

MAX_TRACKS: int = 128
MAX_CLIPS: int = 8_192
MAX_EVENTS_PER_CLIP: int = 65_536
MAX_BLOCK_FRAMES: int = 65_536
MAX_SCHEDULED_EVENTS: int = 65_536
MAX_TEMPO_POINTS: int = 65_536

MIN_SAMPLE_RATE_HZ: float = 8_000.0
MAX_SAMPLE_RATE_HZ: float = 384_000.0
MIN_SAMPLE_RATE_U32: int = 8_000
MAX_SAMPLE_RATE_U32: int = 384_000

MIN_TEMPO_BPM: float = 20.0
MAX_TEMPO_BPM: float = 400.0
MIN_TEMPO_BPM_X100: int = 2_000
MAX_TEMPO_BPM_X100: int = 40_000

MIN_PPQN: int = 1
MAX_PPQN: int = 32_767
MAX_TIME_SIG_NUM: int = 64

MAX_SWING: float = 0.75
MAX_SWING_MILLI: int = 750
MAX_STRENGTH_MILLI: int = 1_000
MAX_GRID_TICKS: int = 1_000_000_000

MAX_TALA_MATRAS: int = 128
MAX_TALA_VIBHAGS: int = 32
MAX_TRACK_NAME_LEN: int = 128

MAX_PITCH_BEND_CENTS: float = 9_600.0
MAX_CLIP_GAIN: float = 4.0
SUBNORMAL_THRESHOLD: float = 1.0e-30

# ---- Fixed-Width Integer Bounds ---------------------------------------------

U8_MAX: int = (1 << 8) - 1
U16_MAX: int = (1 << 16) - 1
U32_MAX: int = (1 << 32) - 1
U64_MAX: int = (1 << 64) - 1
I64_MIN: int = -(1 << 63)
I64_MAX: int = (1 << 63) - 1
U64_BOUND_F64: float = 18_446_744_073_709_551_616.0  # 2**64


class TimelineErrorKind(StrEnum):
    """Warrant-aligned error classification for :class:`TimelineError`."""

    INVALID_PARAMETER = "INVALID_PARAMETER"
    ARITHMETIC_OVERFLOW = "ARITHMETIC_OVERFLOW"
    LIMIT_EXCEEDED = "LIMIT_EXCEEDED"
    OVERLAP = "OVERLAP"
    NOT_FOUND = "NOT_FOUND"
    BUFFER_TOO_SMALL = "BUFFER_TOO_SMALL"


class TimelineError(Exception):
    """Fail-closed error taxonomy for ``daw_timeline`` (DAW04)."""

    def __init__(
        self,
        kind: TimelineErrorKind,
        message: str,
        *,
        field: str | None = None,
        reason: str | None = None,
        context: str | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_val: int | None = None,
        entity: str | None = None,
        entity_id: int | None = None,
        required: int | None = None,
        capacity: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.context = context
        self.limit = limit
        self.actual = actual
        self.max = max_val
        self.entity = entity
        self.id = entity_id
        self.required = required
        self.capacity = capacity

    @classmethod
    def invalid_parameter(cls, field: str, reason: str) -> TimelineError:
        return cls(
            TimelineErrorKind.INVALID_PARAMETER,
            f"invalid parameter '{field}': {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> TimelineError:
        return cls(
            TimelineErrorKind.ARITHMETIC_OVERFLOW,
            f"arithmetic overflow during {context}",
            context=context,
        )

    @classmethod
    def limit_exceeded(cls, limit: str, actual: int, max_val: int) -> TimelineError:
        return cls(
            TimelineErrorKind.LIMIT_EXCEEDED,
            f"{limit} exceeded: {actual} > {max_val}",
            limit=limit,
            actual=actual,
            max_val=max_val,
        )

    @classmethod
    def overlap(cls, context: str) -> TimelineError:
        return cls(
            TimelineErrorKind.OVERLAP,
            f"overlap violation in {context}",
            context=context,
        )

    @classmethod
    def not_found(cls, entity: str, entity_id: int) -> TimelineError:
        return cls(
            TimelineErrorKind.NOT_FOUND,
            f"{entity} with id {entity_id} not found",
            entity=entity,
            entity_id=entity_id,
        )

    @classmethod
    def buffer_too_small(cls, required: int, capacity: int) -> TimelineError:
        return cls(
            TimelineErrorKind.BUFFER_TOO_SMALL,
            f"output event buffer too small: need at least {required}, "
            f"capacity {capacity}",
            required=required,
            capacity=capacity,
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, TimelineError):
            return NotImplemented
        return (
            self.kind == other.kind
            and self.field == other.field
            and self.reason == other.reason
            and self.context == other.context
            and self.limit == other.limit
            and self.actual == other.actual
            and self.max == other.max
            and self.entity == other.entity
            and self.id == other.id
            and self.required == other.required
            and self.capacity == other.capacity
        )


# ---- Numeric Validation Helpers ---------------------------------------------


def _coerce_finite_float(field: str, x: object) -> float:
    """Reject bools, non-numbers, OverflowError on huge ints, and NaN/+-Inf."""
    if isinstance(x, bool) or not isinstance(x, (int, float)):
        raise TimelineError.invalid_parameter(
            field, f"must be a finite real number, got {type(x).__name__}"
        )
    try:
        val = float(x)
    except OverflowError as exc:
        raise TimelineError.invalid_parameter(
            field, "integer value overflows IEEE-754 float64"
        ) from exc
    if not math.isfinite(val):
        raise TimelineError.invalid_parameter(field, f"must be finite, got {val}")
    return val


def canonicalize_float(field: str, x: float) -> float:
    """Flush -0.0 and subnormal magnitudes (< 1e-30) to +0.0; reject NaN/+-Inf."""
    val = _coerce_finite_float(field, x)
    if val == 0.0 or abs(val) < SUBNORMAL_THRESHOLD:
        return 0.0
    return val


def validate_positive_finite(field: str, x: float) -> float:
    """Validate strictly positive finite float >= 1e-30 (CWE-20 / CWE-369)."""
    val = _coerce_finite_float(field, x)
    if val < SUBNORMAL_THRESHOLD:
        raise TimelineError.invalid_parameter(
            field,
            f"must be finite and >= {SUBNORMAL_THRESHOLD:e} "
            f"(non-subnormal positive), got {val}",
        )
    return val


def validate_finite_range(
    field: str, x: float, min_val: float, max_val: float
) -> float:
    """Validate finite float in [min_val, max_val] and FTZ-canonicalize."""
    raw = _coerce_finite_float(field, x)
    if raw < min_val or raw > max_val:
        raise TimelineError.invalid_parameter(
            field, f"{raw} out of range [{min_val}, {max_val}]"
        )
    if raw == 0.0 or abs(raw) < SUBNORMAL_THRESHOLD:
        return 0.0
    return raw


def validate_int_range(
    field: str, val: object, min_val: int, max_val: int
) -> int:
    """Validate non-bool integer within [min_val, max_val]."""
    if isinstance(val, bool) or not isinstance(val, int):
        raise TimelineError.invalid_parameter(
            field, f"must be an integer, got {type(val).__name__}"
        )
    if val < min_val or val > max_val:
        raise TimelineError.invalid_parameter(
            field, f"{val} out of range [{min_val}, {max_val}]"
        )
    return val


def validate_u8(field: str, val: object) -> int:
    return validate_int_range(field, val, 0, U8_MAX)


def validate_u16(field: str, val: object) -> int:
    return validate_int_range(field, val, 0, U16_MAX)


def validate_u32(field: str, val: object) -> int:
    return validate_int_range(field, val, 0, U32_MAX)


def validate_u64(field: str, val: object) -> int:
    return validate_int_range(field, val, 0, U64_MAX)


def validate_i64(field: str, val: object) -> int:
    return validate_int_range(field, val, I64_MIN, I64_MAX)


def checked_add_u64(a: int, b: int, context: str) -> int:
    """Checked unsigned 64-bit addition."""
    res = a + b
    if res < 0 or res > U64_MAX:
        raise TimelineError.arithmetic_overflow(context)
    return res


def checked_mul_u64(a: int, b: int, context: str) -> int:
    """Checked unsigned 64-bit multiplication."""
    res = a * b
    if res < 0 or res > U64_MAX:
        raise TimelineError.arithmetic_overflow(context)
    return res


def try_u64(val: int, context: str) -> int:
    """Convert arbitrary integer into u64 or fail with ARITHMETIC_OVERFLOW."""
    if val < 0 or val > U64_MAX:
        raise TimelineError.arithmetic_overflow(context)
    return val


def round_half_away(x: float) -> int:
    """Round finite float half-way cases away from zero (matching Rust f64::round)."""
    if x >= 0.0:
        return math.floor(x + 0.5)
    return -math.floor(-x + 0.5)


def validate_sample_rate(sample_rate_hz: float) -> float:
    """Validate audio sample rate in [8000.0, 384000.0] Hz."""
    sr = validate_positive_finite("sample_rate_hz", sample_rate_hz)
    if sr < MIN_SAMPLE_RATE_HZ or sr > MAX_SAMPLE_RATE_HZ:
        raise TimelineError.invalid_parameter(
            "sample_rate_hz",
            f"{sr} Hz out of range [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return sr


def validate_sample_rate_u32(sample_rate_hz: int) -> int:
    """Validate integer audio sample rate in [8000, 384000] Hz."""
    sr = validate_u32("sample_rate_hz", sample_rate_hz)
    if sr < MIN_SAMPLE_RATE_U32 or sr > MAX_SAMPLE_RATE_U32:
        raise TimelineError.invalid_parameter(
            "sample_rate_hz",
            f"{sr} Hz out of range [{MIN_SAMPLE_RATE_U32}, {MAX_SAMPLE_RATE_U32}]",
        )
    return sr


def validate_tempo_bpm(tempo_bpm: float) -> float:
    """Validate tempo in [20.0, 400.0] BPM."""
    bpm = validate_positive_finite("tempo_bpm", tempo_bpm)
    if bpm < MIN_TEMPO_BPM or bpm > MAX_TEMPO_BPM:
        raise TimelineError.invalid_parameter(
            "tempo_bpm", f"{bpm} BPM out of range [{MIN_TEMPO_BPM}, {MAX_TEMPO_BPM}]"
        )
    return bpm


def validate_tempo_bpm_x100(tempo_bpm_x100: int) -> int:
    """Validate integer tempo in hundredths of BPM ([2000, 40000])."""
    bpm = validate_u32("tempo_bpm_x100", tempo_bpm_x100)
    if bpm < MIN_TEMPO_BPM_X100 or bpm > MAX_TEMPO_BPM_X100:
        raise TimelineError.invalid_parameter(
            "tempo_bpm_x100",
            f"{bpm} out of range [{MIN_TEMPO_BPM_X100}, {MAX_TEMPO_BPM_X100}]",
        )
    return bpm


def validate_ppqn(ppqn: int) -> int:
    """Validate PPQN in [1, 32767]."""
    val = validate_u16("ppqn", ppqn)
    if val < MIN_PPQN or val > MAX_PPQN:
        raise TimelineError.invalid_parameter(
            "ppqn", f"PPQN {val} out of range [{MIN_PPQN}, {MAX_PPQN}]"
        )
    return val


def validate_block_frames(block_frames: int) -> int:
    """Validate block frame count in [1, MAX_BLOCK_FRAMES]."""
    if isinstance(block_frames, bool) or not isinstance(block_frames, int):
        raise TimelineError.invalid_parameter(
            "block_frames",
            f"must be an integer, got {type(block_frames).__name__}",
        )
    if block_frames <= 0:
        raise TimelineError.invalid_parameter(
            "block_frames", "block_frames must be >= 1"
        )
    if block_frames > MAX_BLOCK_FRAMES:
        raise TimelineError.limit_exceeded(
            "MAX_BLOCK_FRAMES", block_frames, MAX_BLOCK_FRAMES
        )
    return block_frames
