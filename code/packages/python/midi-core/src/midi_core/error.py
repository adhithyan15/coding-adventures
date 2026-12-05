"""Bounds, numeric validation helpers, and fail-closed errors for ``midi_core``."""

from __future__ import annotations

import math

MAX_MIDI_BYTES: int = 16 * 1024 * 1024
"""Maximum Standard MIDI File byte size accepted or emitted (16 MiB, CWE-400)."""

MAX_TRACKS: int = 128
"""Maximum number of ``MTrk`` tracks in an SMF container (CWE-400)."""

MAX_EVENTS: int = 500_000
"""Maximum total MIDI/SysEx/Meta events parsed or encoded (CWE-400 / CWE-835)."""

MAX_SYSEX_BYTES: int = 65_536
"""Maximum payload byte length of a single SysEx event (64 KiB, CWE-400)."""

MAX_META_BYTES: int = 65_536
"""Maximum payload byte length of a single Meta event (64 KiB, CWE-400)."""

MAX_TEMPO_CHANGES: int = 65_536
"""Maximum ``SetTempo`` changes tracked in a ``TempoMap`` (CWE-400)."""

MAX_VLQ_BYTES: int = 4
"""Maximum byte length of a MIDI Variable-Length Quantity (4 bytes, CWE-835)."""

MAX_VLQ_VALUE: int = 0x0FFF_FFFF
"""Maximum 28-bit unsigned value representable as a 4-byte MIDI VLQ."""

MIN_PPQN: int = 1
"""Minimum positive PPQN (ticks per quarter note) timing resolution (CWE-369)."""

MAX_PPQN: int = 32_767
"""Maximum positive PPQN timing resolution (15-bit SMF division field)."""

MIN_TEMPO_US_PER_QUARTER: int = 1
"""Minimum positive tempo in microseconds per quarter note (CWE-369)."""

MAX_TEMPO_US_PER_QUARTER: int = 16_777_215
"""Maximum 24-bit ``SetTempo`` value in microseconds per quarter note."""

DEFAULT_TEMPO_US_PER_QUARTER: int = 500_000
"""Default SMF tempo: 500,000 us/quarter note (120 BPM)."""

MIN_SAMPLE_RATE_HZ: int = 1
"""Minimum positive audio sample rate in Hertz (CWE-369)."""

MAX_SAMPLE_RATE_HZ: int = 384_000
"""Maximum supported audio sample rate in Hertz (384 kHz, CWE-400)."""

PITCH_BEND_CENTER: int = 8_192
"""14-bit MIDI pitch bend center value (``0x2000 = 8192``)."""

PITCH_BEND_MAX: int = 16_383
"""Maximum 14-bit MIDI pitch bend value (``0x3FFF = 16383``)."""

DEFAULT_MPE_BEND_RANGE_SEMITONES: int = 48
"""Default MPE member channel pitch bend range in semitones (``+/-48``)."""

MAX_MPE_BEND_RANGE_SEMITONES: int = 96
"""Maximum supported MPE pitch bend range in semitones (``+/-96``)."""

U8_MAX: int = 0xFF
I8_MIN: int = -128
I8_MAX: int = 127
U16_MAX: int = 0xFFFF
U32_MAX: int = 0xFFFF_FFFF
U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
I64_MIN: int = -(1 << 63)
I64_MAX: int = (1 << 63) - 1
U128_MAX: int = (1 << 128) - 1

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-zero (FTZ) threshold canonicalizing denormals and ``-0.0`` to ``+0.0``."""

_SAFE_INT_STR_LIMIT: int = 1 << 128


def safe_repr(value: object) -> str:
    """Bounded O(1) string representation for error formatting (CWE-400)."""
    if isinstance(value, bool):
        return repr(value)
    if isinstance(value, int):
        if value < -_SAFE_INT_STR_LIMIT or value > _SAFE_INT_STR_LIMIT:
            return "<out-of-range int>"
        return str(value)
    if isinstance(value, float):
        return repr(value)
    if isinstance(value, str):
        if len(value) > 64:
            return f"<str len={len(value)}>"
        return repr(value)
    return f"<{type(value).__name__}>"


class MidiError(ValueError):
    """Fail-closed error type for VLQ, MIDI/MPE, SMF, and tempo-map operations."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        reason: str | None = None,
        track_index: int | None = None,
        context: str | None = None,
        value: int | None = None,
        offset: int | None = None,
        status: int | None = None,
        byte: int | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_value: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.track_index = track_index
        self.context = context
        self.value = value
        self.offset = offset
        self.status = status
        self.byte = byte
        self.limit = limit
        self.actual = actual
        self.max = max_value

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, MidiError):
            return False
        return (
            self.kind,
            self.field,
            self.reason,
            self.track_index,
            self.context,
            self.value,
            self.offset,
            self.status,
            self.byte,
            self.limit,
            self.actual,
            self.max,
        ) == (
            other.kind,
            other.field,
            other.reason,
            other.track_index,
            other.context,
            other.value,
            other.offset,
            other.status,
            other.byte,
            other.limit,
            other.actual,
            other.max,
        )

    @classmethod
    def invalid_header(cls, reason: str) -> MidiError:
        """Create an ``InvalidHeader`` error (CWE-20)."""
        return cls("InvalidHeader", f"invalid SMF header: {reason}", reason=reason)

    @classmethod
    def invalid_track_header(cls, track_index: int, reason: str) -> MidiError:
        """Create an ``InvalidTrackHeader`` error (CWE-20)."""
        return cls(
            "InvalidTrackHeader",
            f"invalid SMF track {track_index} header: {reason}",
            track_index=track_index,
            reason=reason,
        )

    @classmethod
    def unexpected_eof(cls, context: str) -> MidiError:
        """Create an ``UnexpectedEof`` error (CWE-125)."""
        return cls(
            "UnexpectedEof",
            f"unexpected end of MIDI input while reading {context}",
            context=context,
        )

    @classmethod
    def vlq_too_long(cls) -> MidiError:
        """Create a ``VlqTooLong`` error (CWE-835)."""
        return cls(
            "VlqTooLong",
            f"VLQ exceeded maximum of {MAX_VLQ_BYTES} bytes",
        )

    @classmethod
    def vlq_overflow(cls, value: int) -> MidiError:
        """Create a ``VlqOverflow`` error (CWE-190)."""
        return cls(
            "VlqOverflow",
            f"VLQ value {safe_repr(value)} exceeds 28-bit maximum {MAX_VLQ_VALUE}",
            value=value,
        )

    @classmethod
    def missing_status_byte(cls, track_index: int, offset: int) -> MidiError:
        """Create a ``MissingStatusByte`` error (CWE-20)."""
        return cls(
            "MissingStatusByte",
            f"track {track_index} offset {offset}: "
            "data byte without active running status",
            track_index=track_index,
            offset=offset,
        )

    @classmethod
    def invalid_status_byte(cls, status: int, offset: int) -> MidiError:
        """Create an ``InvalidStatusByte`` error (CWE-20)."""
        return cls(
            "InvalidStatusByte",
            f"offset {offset}: invalid SMF status byte 0x{status:02X}",
            status=status,
            offset=offset,
        )

    @classmethod
    def invalid_data_byte(cls, byte: int, offset: int) -> MidiError:
        """Create an ``InvalidDataByte`` error (CWE-20)."""
        return cls(
            "InvalidDataByte",
            f"offset {offset}: expected 7-bit MIDI data byte (< 0x80), "
            f"got 0x{byte:02X}",
            byte=byte,
            offset=offset,
        )

    @classmethod
    def limit_exceeded(cls, limit: str, actual: int, max_value: int) -> MidiError:
        """Create a ``LimitExceeded`` error (CWE-400)."""
        return cls(
            "LimitExceeded",
            f"{limit} exceeded: {safe_repr(actual)} > {safe_repr(max_value)}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def invalid_parameter(cls, field: str, reason: str) -> MidiError:
        """Create an ``InvalidParameter`` error (CWE-20 / CWE-369)."""
        return cls(
            "InvalidParameter",
            f"invalid parameter '{field}': {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> MidiError:
        """Create an ``ArithmeticOverflow`` error (CWE-190)."""
        return cls(
            "ArithmeticOverflow",
            f"integer overflow during {context}",
            context=context,
        )

    @classmethod
    def track_length_mismatch(cls, track_index: int, reason: str) -> MidiError:
        """Create a ``TrackLengthMismatch`` error (CWE-20 / CWE-125)."""
        return cls(
            "TrackLengthMismatch",
            f"track {track_index} length mismatch: {reason}",
            track_index=track_index,
            reason=reason,
        )


def flush_denormal(value: float) -> float:
    """Canonicalize subnormals (``|x| < 1.0e-30``) and ``-0.0`` to ``+0.0``."""
    if not math.isfinite(value) or value == 0.0 or abs(value) < SUBNORMAL_THRESHOLD:
        return 0.0
    return value


def require_int_range(field: str, value: object, min_val: int, max_val: int) -> int:
    """Validate strict non-bool integer within ``[min_val, max_val]``."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise MidiError.invalid_parameter(
            field,
            f"expected strict int in [{min_val}, {max_val}], got {safe_repr(value)}",
        )
    if value < min_val or value > max_val:
        raise MidiError.invalid_parameter(
            field,
            f"value {safe_repr(value)} out of range [{min_val}, {max_val}]",
        )
    return value


def require_u8(field: str, value: object) -> int:
    """Validate an unsigned 8-bit integer (``0..=255``), rejecting ``bool``."""
    return require_int_range(field, value, 0, U8_MAX)


def require_i8(field: str, value: object) -> int:
    """Validate a signed 8-bit integer (``-128..=127``), rejecting ``bool``."""
    return require_int_range(field, value, I8_MIN, I8_MAX)


def require_u16(field: str, value: object) -> int:
    """Validate an unsigned 16-bit integer (``0..=65535``), rejecting ``bool``."""
    return require_int_range(field, value, 0, U16_MAX)


def require_u32(field: str, value: object) -> int:
    """Validate an unsigned 32-bit integer (``0..=4294967295``), rejecting ``bool``."""
    return require_int_range(field, value, 0, U32_MAX)


def require_u64(field: str, value: object) -> int:
    """Validate an unsigned 64-bit integer (``0..=2^64-1``), rejecting ``bool``."""
    return require_int_range(field, value, 0, U64_MAX)


def require_finite_float(field: str, value: object) -> float:
    """Validate a finite number (rejects ``bool``, ``NaN``, ``+/-Inf``, huge ints)."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise MidiError.invalid_parameter(
            field,
            f"expected finite number (not bool), got {safe_repr(value)}",
        )
    try:
        fx = float(value)
    except OverflowError as exc:
        raise MidiError.invalid_parameter(
            field,
            f"numeric value overflows IEEE 754 float range: {safe_repr(value)}",
        ) from exc
    if not math.isfinite(fx):
        raise MidiError.invalid_parameter(
            field,
            f"value must be finite (not NaN or Inf), got {safe_repr(value)}",
        )
    return fx


def require_bytes_like(field: str, data: object) -> memoryview:
    """Validate a bytes-like buffer and return an unsigned-byte ``memoryview``."""
    if not isinstance(data, bytes | bytearray | memoryview):
        raise MidiError.invalid_parameter(
            field,
            f"expected bytes, bytearray, or memoryview, got {safe_repr(data)}",
        )
    try:
        return memoryview(data).cast("B")
    except (TypeError, ValueError) as exc:
        raise MidiError.invalid_parameter(field, "invalid byte buffer layout") from exc


def checked_u128_mul(lhs: int, rhs: int, context: str) -> int:
    """Multiply two non-negative integers with explicit ``u128`` overflow check."""
    prod = lhs * rhs
    if prod < 0 or prod > U128_MAX:
        raise MidiError.arithmetic_overflow(context)
    return prod


def checked_u128_add(lhs: int, rhs: int, context: str) -> int:
    """Add two non-negative integers with explicit ``u128`` overflow check."""
    total = lhs + rhs
    if total < 0 or total > U128_MAX:
        raise MidiError.arithmetic_overflow(context)
    return total


def checked_u64(value: int, context: str) -> int:
    """Check that an integer fits in ``u64`` (``0..=U64_MAX``)."""
    if value < 0 or value > U64_MAX:
        raise MidiError.arithmetic_overflow(context)
    return value


def div_trunc(numerator: int, denominator: int) -> int:
    """Exact integer division truncated toward zero (matching Rust ``i64 / i64``)."""
    if numerator < 0:
        return -(abs(numerator) // denominator)
    return numerator // denominator


def round_half_away(value: float) -> float:
    """Round finite float half-away-from-zero (matching Rust ``f64::round``)."""
    if abs(value) >= 4_503_599_627_370_496.0:
        return flush_denormal(value)
    return flush_denormal(math.copysign(math.floor(abs(value) + 0.5), value))
