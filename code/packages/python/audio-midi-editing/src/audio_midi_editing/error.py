"""Security bounds, numeric hygiene, and fail-closed error taxonomy for
``audio_midi_editing`` (``AUD09``).

Every public constructor, dataclass, and editing routine validates inputs
upfront against:

- **CWE-20**: Non-finite floats (``NaN``, ``+/-Inf``), booleans passed where
  numbers are expected, strings/byte buffers passed where note or sample
  sequences are expected, out-of-range MIDI fields, ``-0.0``, and subnormals
  (``|x| < SUBNORMAL_THRESHOLD``).
- **CWE-190 / CWE-369**: Checked integer bounds and explicit rejection of zero
  divisors (``ppqn == 0``, ``grid_ticks == 0``, ``tuplet_actual == 0``,
  ``bend_range == 0``).
- **CWE-400 / CWE-407 / CWE-789**: Strict caps on events (``MAX_EVENTS``),
  groove steps (``MAX_GROOVE_STEPS``), curve points (``MAX_CURVE_POINTS``),
  interpolated points (``MAX_INTERP_POINTS``), audio samples
  (``MAX_AUDIO_SAMPLES``), cumulative allocated bytes (``MAX_ALLOC_BYTES``),
  and per-session loop work (``MAX_WORK_BUDGET``).
- **CWE-1333**: Zero regular expressions anywhere in the package.
"""

from __future__ import annotations

import math
from collections.abc import Sequence

MAX_EVENTS: int = 500_000
MAX_TRACKS: int = 128
MAX_MIDI_BYTES: int = 16 * 1024 * 1024
MAX_SYSEX_BYTES: int = 65_536
MAX_META_BYTES: int = 65_536
MAX_TEMPO_CHANGES: int = 65_536
MAX_VLQ_BYTES: int = 4
MAX_VLQ_VALUE: int = 0x0FFF_FFFF
MAX_CHORD_VOICES: int = 16
MAX_GROOVE_STEPS: int = 1_024
MAX_CURVE_POINTS: int = 500_000
MAX_INTERP_POINTS: int = 500_000
MAX_AUDIO_SAMPLES: int = 16_777_216
MIN_PPQN: int = 1
MAX_PPQN: int = 32_767
MIN_BPM: float = 1.0
MAX_BPM: float = 1_000.0
MIN_SAMPLE_RATE_HZ: float = 1_000.0
MAX_SAMPLE_RATE_HZ: float = 192_000.0
MAX_TICK: int = 1_000_000_000_000
MAX_GRID_TICKS: int = 1_000_000_000
MAX_SWING_RATIO: float = 0.75
MAX_SWING_MILLI: int = 750
MAX_HUMANIZE_TIMING_TICKS: int = MAX_PPQN * 4
MAX_HUMANIZE_VELOCITY: int = 127
MAX_HUMANIZE_DURATION_TICKS: int = MAX_PPQN * 4
MAX_GROOVE_OFFSET_TICKS: int = MAX_PPQN * 4
MAX_MPE_BEND_RANGE_SEMITONES: int = 96
DEFAULT_MPE_BEND_RANGE_SEMITONES: int = 48
MAX_PITCH_BEND_CENTS: float = 9_600.0
MAX_CURVE_VALUE: float = 1.0e6
MAX_WORK_BUDGET: int = 268_435_456
MAX_ALLOC_BYTES: int = 67_108_864
SUBNORMAL_THRESHOLD: float = 1.0e-30

PITCH_BEND_CENTER: int = 8_192
PITCH_BEND_MAX: int = 16_383
MIN_TEMPO_US_PER_QUARTER: int = 1
MAX_TEMPO_US_PER_QUARTER: int = 16_777_215
DEFAULT_TEMPO_US_PER_QUARTER: int = 500_000

U64_MAX: int = (1 << 64) - 1
I64_MIN: int = -(1 << 63)
I64_MAX: int = (1 << 63) - 1

# Deterministic per-element allocation sizes matching AUD09 budget accounting.
ELEMENT_BYTES_NOTE: int = 32
ELEMENT_BYTES_CURVE_POINT: int = 16
ELEMENT_BYTES_U64: int = 8
ELEMENT_BYTES_F64: int = 8
ELEMENT_BYTES_BOOL: int = 1
ELEMENT_BYTES_INDEX_PAIR: int = 16
ELEMENT_BYTES_MIDI_EVENT: int = 24
ELEMENT_BYTES_TIMED_MSG: int = 24


class MidiEditError(ValueError):
    """Fail-closed error taxonomy for ``audio_midi_editing`` (``AUD09``)."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        reason: str | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_value: int | None = None,
        context: str | None = None,
        requested: int | None = None,
        remaining: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.context = context
        self.requested = requested
        self.remaining = remaining

    @classmethod
    def non_finite_input(cls, field: str) -> MidiEditError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite float input in '{field}'",
            field=field,
        )

    @classmethod
    def invalid_parameter(cls, field: str, reason: str) -> MidiEditError:
        """Create an ``InvalidParameter`` error (**CWE-20**)."""
        return cls(
            "InvalidParameter",
            f"invalid parameter '{field}': {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def zero_division(cls, field: str) -> MidiEditError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"zero divisor or zero step in '{field}'",
            field=field,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> MidiEditError:
        """Create a ``LimitExceeded`` error (**CWE-400 / CWE-789**)."""
        return cls(
            "LimitExceeded",
            f"{limit} exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> MidiEditError:
        """Create an ``ArithmeticOverflow`` error (**CWE-190 / CWE-191**)."""
        return cls(
            "ArithmeticOverflow",
            f"checked arithmetic overflow in {context}",
            context=context,
        )

    @classmethod
    def out_of_bounds(cls, context: str) -> MidiEditError:
        """Create an ``OutOfBounds`` error (**CWE-20 / CWE-125**)."""
        return cls(
            "OutOfBounds",
            f"value out of bounds in {context}",
            context=context,
        )

    @classmethod
    def work_budget_exhausted(
        cls, requested: int, remaining: int
    ) -> MidiEditError:
        """Create a ``WorkBudgetExhausted`` error (**CWE-400 / CWE-407**)."""
        return cls(
            "WorkBudgetExhausted",
            (
                f"work budget exhausted: requested {requested}, "
                f"remaining {remaining}"
            ),
            requested=requested,
            remaining=remaining,
        )


def validate_int_no_bool(field: str, value: object) -> int:
    """Validate an exact ``int`` while rejecting ``bool`` (**CWE-20**)."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise MidiEditError.invalid_parameter(
            field, f"must be an integer, got {type(value).__name__}"
        )
    return value


def validate_bool_strict(field: str, value: object) -> bool:
    """Validate a strict ``bool`` (**CWE-20**)."""
    if not isinstance(value, bool):
        raise MidiEditError.invalid_parameter(
            field, f"must be a bool, got {type(value).__name__}"
        )
    return value


def validate_u64(field: str, value: object) -> int:
    """Validate an unsigned 64-bit integer in ``[0, 2^64 - 1]``."""
    v = validate_int_no_bool(field, value)
    if v < 0:
        raise MidiEditError.invalid_parameter(field, "must be >= 0")
    if v > U64_MAX:
        raise MidiEditError.arithmetic_overflow(field)
    return v


def validate_u128_no_bool(field: str, value: object) -> int:
    """Validate a non-negative integer in ``[0, 2^128 - 1]``."""
    v = validate_int_no_bool(field, value)
    if v < 0:
        raise MidiEditError.invalid_parameter(field, "must be >= 0")
    if v >= (1 << 128):
        raise MidiEditError.arithmetic_overflow(field)
    return v


def validate_sequence_bounds(
    seq: object, field: str, max_len: int
) -> Sequence[object]:
    """Validate sequence type (rejecting strings/bytes) and max length upfront.

    Checked before any ``list(...)`` or ``tuple(...)`` materialization so
    unbounded generators or oversized payloads cannot trigger OOM (**CWE-400**).
    """
    if isinstance(seq, (str, bytes, bytearray, memoryview)) or not isinstance(
        seq, Sequence
    ):
        raise MidiEditError.invalid_parameter(
            field, f"must be a sequence, got {type(seq).__name__}"
        )
    if len(seq) > max_len:
        raise MidiEditError.limit_exceeded(field, len(seq), max_len)
    return seq


def validate_bytes_input(
    data: object, context: str = "smf", max_len: int = MAX_MIDI_BYTES
) -> memoryview:
    """Validate a 1-D unsigned byte buffer and length bound upfront."""
    if not isinstance(data, (bytes, bytearray, memoryview)):
        raise MidiEditError.invalid_parameter(
            context, f"expected bytes-like input, got {type(data).__name__}"
        )
    mv = memoryview(data)
    if mv.ndim != 1 or mv.format != "B":
        raise MidiEditError.invalid_parameter(
            context, "expected 1-D unsigned byte buffer"
        )
    if len(mv) > max_len:
        raise MidiEditError.limit_exceeded("MAX_MIDI_BYTES", len(mv), max_len)
    return mv


def canonicalize_f64(field: str, value: object) -> float:
    """Reject booleans/non-numbers and ``NaN``/``+/-Inf``, and flush ``-0.0``
    and subnormals (``|x| < SUBNORMAL_THRESHOLD``) to ``+0.0`` (**CWE-20**).
    """
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise MidiEditError.invalid_parameter(
            field, f"must be a finite number, got {type(value).__name__}"
        )
    try:
        fval = float(value)
    except OverflowError as exc:
        raise MidiEditError.non_finite_input(field) from exc
    if not math.isfinite(fval):
        raise MidiEditError.non_finite_input(field)
    if abs(fval) < SUBNORMAL_THRESHOLD:
        return 0.0
    return fval


def validate_finite_range(
    field: str, value: object, min_val: float, max_val: float
) -> float:
    """Validate a finite float in ``[min_val, max_val]`` with FTZ ``1e-30``."""
    c = canonicalize_f64(field, value)
    if c < min_val or c > max_val:
        raise MidiEditError.invalid_parameter(
            field, f"value {c} out of range [{min_val}, {max_val}]"
        )
    return c


def validate_positive_finite(
    field: str, value: object, max_val: float
) -> float:
    """Validate a finite strictly positive float in ``(0, max_val]``."""
    c = canonicalize_f64(field, value)
    if c <= 0.0:
        raise MidiEditError.zero_division(field)
    if c > max_val:
        raise MidiEditError.invalid_parameter(
            field, f"value {c} exceeds maximum {max_val}"
        )
    return c


def validate_channel(channel: object) -> int:
    """Validate a 0-based MIDI channel in ``0..=15``."""
    ch = validate_int_no_bool("channel", channel)
    if ch < 0 or ch > 15:
        raise MidiEditError.invalid_parameter(
            "channel", f"channel {ch} out of 0..=15"
        )
    return ch


def validate_data7(field: str, value: object) -> int:
    """Validate a 7-bit MIDI data value in ``0..=127``."""
    v = validate_int_no_bool(field, value)
    if v < 0 or v > 127:
        raise MidiEditError.invalid_parameter(
            field, f"{field} {v} out of 0..=127"
        )
    return v


def validate_ppqn(ppqn: object) -> int:
    """Validate PPQN in ``1..=MAX_PPQN``."""
    p = validate_int_no_bool("ppqn", ppqn)
    if p < 0:
        raise MidiEditError.invalid_parameter("ppqn", "ppqn must be >= 0")
    if p == 0:
        raise MidiEditError.zero_division("ppqn")
    if p > MAX_PPQN:
        raise MidiEditError.limit_exceeded("MAX_PPQN", p, MAX_PPQN)
    return p


def validate_tick(field: str, tick: object) -> int:
    """Validate an absolute tick or duration bound in ``[0, MAX_TICK]``."""
    t = validate_int_no_bool(field, tick)
    if t < 0:
        raise MidiEditError.invalid_parameter(field, "tick must be >= 0")
    if t > MAX_TICK:
        raise MidiEditError.limit_exceeded("MAX_TICK", t, MAX_TICK)
    return t


def validate_bpm(bpm: object) -> float:
    """Validate musical tempo in BPM in ``[MIN_BPM, MAX_BPM]``."""
    c = canonicalize_f64("bpm", bpm)
    if c <= 0.0:
        raise MidiEditError.zero_division("bpm")
    if c < MIN_BPM or c > MAX_BPM:
        raise MidiEditError.invalid_parameter(
            "bpm", f"bpm {c} out of [{MIN_BPM}, {MAX_BPM}]"
        )
    return c


def validate_sample_rate(sample_rate_hz: object) -> float:
    """Validate audio sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    c = canonicalize_f64("sample_rate_hz", sample_rate_hz)
    if c <= 0.0:
        raise MidiEditError.zero_division("sample_rate_hz")
    if c < MIN_SAMPLE_RATE_HZ or c > MAX_SAMPLE_RATE_HZ:
        raise MidiEditError.invalid_parameter(
            "sample_rate_hz",
            f"sample_rate_hz {c} out of [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return c


def checked_alloc_bytes(count: object, elem_bytes: object) -> int:
    """Compute ``count * elem_bytes`` safely (**CWE-190 / CWE-789**)."""
    c = validate_int_no_bool("count", count)
    e = validate_int_no_bool("elem_bytes", elem_bytes)
    if c < 0 or e <= 0:
        raise MidiEditError.invalid_parameter(
            "alloc", "count must be >= 0 and elem_bytes must be >= 1"
        )
    total = c * e
    if total > U64_MAX:
        raise MidiEditError.arithmetic_overflow("allocation byte count")
    return total


def rust_round(value: float) -> int:
    """Round half-away-from-zero to nearest integer matching Rust ``f64::round``."""
    if value >= 0.0:
        return math.floor(value + 0.5)
    return math.ceil(value - 0.5)
