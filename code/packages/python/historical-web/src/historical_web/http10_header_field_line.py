"""One exact HTTP/1.0 header field line from RFC 1945 section 4.2."""

from __future__ import annotations

from dataclasses import dataclass

from .http10_status_line import _valid_reason_octet as _valid_field_value_octet

_CRLF = b"\r\n"
_TOKEN_TSPECIALS = frozenset(
    (
        0x22,
        0x28,
        0x29,
        0x2C,
        0x2F,
        0x3A,
        0x3B,
        0x3C,
        0x3D,
        0x3E,
        0x3F,
        0x40,
        0x5B,
        0x5C,
        0x5D,
        0x7B,
        0x7D,
    )
)


def _valid_field_name_octet(octet: int) -> bool:
    """RFC 1945 token is ASCII CHAR excluding CTLs and tspecials."""
    return 0x21 <= octet <= 0x7E and octet not in _TOKEN_TSPECIALS


def _check_field_name(name: bytes) -> None:
    if not name or any(not _valid_field_name_octet(octet) for octet in name):
        raise ValueError("name must be a nonempty RFC 1945 token")


def _check_field_value(value: bytes) -> None:
    if any(not _valid_field_value_octet(octet) for octet in value):
        raise ValueError("value contains an invalid HTTP field octet")


@dataclass(frozen=True, slots=True)
class Http10HeaderFieldLine:
    """An immutable, byte-preserving field name and opaque field value."""

    name: bytes
    value: bytes

    def __post_init__(self) -> None:
        # Type errors take precedence over all field-domain errors.
        if type(self.name) is not bytes:
            raise TypeError("name must be an exact built-in bytes value")
        if type(self.value) is not bytes:
            raise TypeError("value must be an exact built-in bytes value")
        _check_field_name(self.name)
        _check_field_value(self.value)


def parse_http10_header_field_line(wire: bytes) -> Http10HeaderFieldLine:
    """Parse exactly one ``field-name ':' field-value CRLF`` line.

    The first colon separates the name from the value. No whitespace is
    stripped and no bytes are interpreted as text.
    """
    if type(wire) is not bytes:
        raise TypeError("wire must be an exact built-in bytes value")
    if len(wire) < 4 or not wire.endswith(_CRLF):
        raise ValueError("header field line must end with one CRLF")

    delimiter = wire.find(b":")
    if delimiter <= 0:
        raise ValueError("header field line must begin with a nonempty token")

    name = wire[:delimiter]
    value = wire[delimiter + 1 : -len(_CRLF)]
    return Http10HeaderFieldLine(name=name, value=value)
