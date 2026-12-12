"""One exact HTTP/1.0 status-line profile from RFC 1945 section 6.1."""

from __future__ import annotations

from dataclasses import dataclass

_STATUS_PREFIX = b"HTTP/1.0 "
_STATUS_LINE_END = b"\r\n"
_STATUS_OFFSET = len(_STATUS_PREFIX)


def _check_status_code_type(status_code: object) -> None:
    if type(status_code) is not int:
        raise TypeError("status_code must be an exact built-in int")


def _check_reason_type(reason: object) -> None:
    if type(reason) is not bytes:
        raise TypeError("reason must be an exact built-in bytes value")


def _check_status_code_range(status_code: int) -> None:
    if not 100 <= status_code <= 599:
        raise ValueError("status_code must be in the range 100 through 599")


def _valid_reason_octet(octet: int) -> bool:
    """RFC TEXT admits HT and non-control bytes, but not CR, LF, or DEL."""
    return octet == 0x09 or (0x20 <= octet <= 0xFF and octet != 0x7F)


def _check_reason_bytes(reason: bytes) -> None:
    if any(not _valid_reason_octet(octet) for octet in reason):
        raise ValueError(
            "reason may contain only HT or non-control bytes other than DEL"
        )


@dataclass(frozen=True, slots=True)
class Http10StatusLine:
    """Immutable, byte-preserving status and reason fields for one response line."""

    status_code: int
    reason: bytes

    def __post_init__(self) -> None:
        # Type errors have precedence over value-domain errors for both fields.
        _check_status_code_type(self.status_code)
        _check_reason_type(self.reason)
        _check_status_code_range(self.status_code)
        _check_reason_bytes(self.reason)


def parse_http10_status_line(wire: bytes) -> Http10StatusLine:
    """Parse one exact ``HTTP/1.0 SP 3DIGIT SP reason CRLF`` line.

    The second SP is required even for an empty reason. Parsing consumes the
    complete byte string; it does not skip or return a response body.
    """
    if type(wire) is not bytes:
        raise TypeError("wire must be an exact built-in bytes value")

    # The smallest complete line has the fixed prefix, three digits, the
    # required reason separator, and the final CRLF; this also makes every
    # fixed-position slice below safe.
    minimum_length = len(_STATUS_PREFIX) + 3 + 1 + len(_STATUS_LINE_END)
    if len(wire) < minimum_length:
        raise ValueError("status line is incomplete")
    if not wire.startswith(_STATUS_PREFIX):
        raise ValueError("status line must begin with exact HTTP/1.0 and SP")
    if not wire.endswith(_STATUS_LINE_END):
        raise ValueError("status line must end with CRLF and contain no trailing bytes")

    digits_end = _STATUS_OFFSET + 3
    digits = wire[_STATUS_OFFSET:digits_end]
    if any(octet < 0x30 or octet > 0x39 for octet in digits):
        raise ValueError("status code must contain exactly three ASCII digits")
    if wire[digits_end] != 0x20:
        raise ValueError("status code must be followed by the required SP")

    status_code = int(digits)
    reason = wire[digits_end + 1 : -len(_STATUS_LINE_END)]
    return Http10StatusLine(status_code=status_code, reason=reason)


def encode_http10_status_line(status_code: int, reason: bytes) -> bytes:
    """Encode validated fields using canonical HTTP/1.0 spacing and CRLF."""
    Http10StatusLine(status_code=status_code, reason=reason)
    return b"".join(
        (
            _STATUS_PREFIX,
            f"{status_code:03d}".encode("ascii"),
            b" ",
            reason,
            _STATUS_LINE_END,
        )
    )
