"""Error types, O(1) bounded error formatting, and input validation helpers (`IND01`).

All error messages are truncated to at most ``MAX_ERROR_MESSAGE_BYTES`` on a
UTF-8 scalar boundary so hostile inputs cannot trigger unbounded error string
allocations (**CWE-400**). Numeric validators reject booleans, non-finite
floats, huge integers, and out-of-range values before flush-to-zero (FTZ)
canonicalization (**CWE-20 / CWE-190**).
"""

from __future__ import annotations

import math
from collections.abc import Sequence

MAX_ERROR_MESSAGE_BYTES: int = 256
"""Maximum UTF-8 byte length stored in any ``MusicTheoryError`` message."""

U8_MAX: int = 0xFF
U16_MAX: int = 0xFFFF
U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
U128_MAX: int = (1 << 128) - 1
I8_MIN: int = -128
I8_MAX: int = 127
I32_MIN: int = -(1 << 31)
I32_MAX: int = (1 << 31) - 1
I64_MIN: int = -(1 << 63)
I64_MAX: int = (1 << 63) - 1

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-zero (FTZ) threshold canonicalizing denormals and ``-0.0`` to ``+0.0``."""

_MAX_INT_FOR_FLOAT: int = 1 << 1020


def bound_utf8_prefix(raw: str, max_bytes: int) -> str:
    """Truncate ``raw`` to at most ``max_bytes`` UTF-8 bytes on a char boundary."""
    if len(raw) <= max_bytes:
        encoded = raw.encode("utf-8")
        if len(encoded) <= max_bytes:
            return raw
        end = max_bytes
        while end > 0 and (encoded[end] & 0xC0) == 0x80:
            end -= 1
        return encoded[:end].decode("utf-8")
    encoded = raw[:max_bytes].encode("utf-8")
    if len(encoded) <= max_bytes:
        return raw[:max_bytes]
    end = max_bytes
    while end > 0 and (encoded[end] & 0xC0) == 0x80:
        end -= 1
    return encoded[:end].decode("utf-8")


def bound_error_message(message: str) -> str:
    """Truncate ``message`` to at most ``MAX_ERROR_MESSAGE_BYTES`` UTF-8 bytes."""
    raw = str(message)
    if len(raw) <= MAX_ERROR_MESSAGE_BYTES:
        encoded = raw.encode("utf-8")
        if len(encoded) <= MAX_ERROR_MESSAGE_BYTES:
            return raw
    ellipsis = "..."
    max_prefix = max(0, MAX_ERROR_MESSAGE_BYTES - len(ellipsis))
    return bound_utf8_prefix(raw, max_prefix) + ellipsis


class MusicTheoryError(ValueError):
    """Errors produced by ``indian_music_theory`` validation, parsing, and export."""

    def __init__(self, kind: str, message: str, *, _prefix: str = "") -> None:
        bounded = bound_error_message(message)
        formatted = f"{_prefix}: {bounded}" if _prefix else bounded
        super().__init__(formatted)
        self.kind = kind
        self.message = bounded

    @classmethod
    def invalid_input(cls, msg: str) -> MusicTheoryError:
        """Construct an ``InvalidInput`` error with O(1) bounded message length."""
        return cls("InvalidInput", msg, _prefix="invalid input")

    @classmethod
    def overflow(cls, msg: str) -> MusicTheoryError:
        """Construct an ``Overflow`` error with O(1) bounded message length."""
        return cls("Overflow", msg, _prefix="arithmetic overflow")

    @classmethod
    def malformed_scale(cls, msg: str) -> MusicTheoryError:
        """Construct a ``MalformedScale`` error with O(1) bounded message length."""
        return cls("MalformedScale", msg, _prefix="malformed scale")

    @classmethod
    def capacity_exceeded(cls, msg: str) -> MusicTheoryError:
        """Construct a ``CapacityExceeded`` error with O(1) bounded message length."""
        return cls("CapacityExceeded", msg, _prefix="capacity exceeded")


def flush_denormal(value: float) -> float:
    """Canonicalize ``-0.0`` and subnormal floats below ``1e-30`` to ``+0.0``."""
    if value == 0.0 or abs(value) < SUBNORMAL_THRESHOLD:
        return 0.0
    return value


def validate_finite_raw(field: str, value: object) -> float:
    """Validate that ``value`` is a finite real number without FTZ flushing."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise MusicTheoryError.invalid_input(
            f"{field} must be a finite real number"
        )
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        raise MusicTheoryError.invalid_input(
            f"{field} integer magnitude exceeds finite float range"
        )
    fx = float(value)
    if not math.isfinite(fx):
        raise MusicTheoryError.invalid_input(f"{field} must be finite, got {fx}")
    return fx


def validate_finite_range(
    field: str,
    value: object,
    min_val: float,
    max_val: float,
    *,
    inclusive_min: bool = True,
    inclusive_max: bool = True,
    flush_ftz: bool = True,
) -> float:
    """Validate finite bounds BEFORE applying FTZ flushing."""
    fx = validate_finite_raw(field, value)
    too_low = fx < min_val if inclusive_min else fx <= min_val
    too_high = fx > max_val if inclusive_max else fx >= max_val
    if too_low or too_high:
        left = "[" if inclusive_min else "("
        right = "]" if inclusive_max else ")"
        raise MusicTheoryError.invalid_input(
            f"{field} must be finite and in {left}{min_val}, {max_val}{right}, got {fx}"
        )
    return flush_denormal(fx) if flush_ftz else fx


def validate_int_range(field: str, value: object, min_val: int, max_val: int) -> int:
    """Validate that ``value`` is a non-bool integer in ``[min_val, max_val]``."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise MusicTheoryError.invalid_input(
            f"{field} must be an integer in [{min_val}, {max_val}]"
        )
    if value < min_val or value > max_val:
        raise MusicTheoryError.invalid_input(
            f"{field} must be in [{min_val}, {max_val}], got {value}"
        )
    return value


def validate_sequence(
    field: str, value: object, *, max_len: int | None = None
) -> list[object]:
    """Validate and copy a sequence, rejecting text/bytes and oversized inputs."""
    if isinstance(value, str | bytes | bytearray | memoryview) or not isinstance(
        value, Sequence
    ):
        raise MusicTheoryError.invalid_input(
            f"{field} must be a non-string/non-bytes sequence"
        )
    if max_len is not None and len(value) > max_len:
        raise MusicTheoryError.capacity_exceeded(
            f"{field} length {len(value)} exceeds max ({max_len})"
        )
    return list(value)
