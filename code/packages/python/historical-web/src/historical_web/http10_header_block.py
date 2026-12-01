"""One complete HTTP/1.0 header block, ending at its required empty line."""

from __future__ import annotations

from .http10_header_field_line import (
    Http10HeaderFieldLine,
    parse_http10_header_field_line,
)

_CRLF = b"\r\n"


def parse_http10_header_block(wire: bytes) -> tuple[Http10HeaderFieldLine, ...]:
    """Parse zero or more HWEB29 field lines and one final empty line.

    The parser consumes the complete exact ``bytes`` input. It returns fields
    in source order, preserving duplicate names and their original bytes.
    """
    if type(wire) is not bytes:
        raise TypeError("wire must be an exact built-in bytes value")

    fields: list[Http10HeaderFieldLine] = []
    cursor = 0
    while True:
        line_end = wire.find(_CRLF, cursor)
        if line_end < 0:
            raise ValueError("header block is missing its final empty line")
        next_cursor = line_end + len(_CRLF)
        if line_end == cursor:
            if next_cursor != len(wire):
                raise ValueError("bytes follow the header block terminator")
            return tuple(fields)

        fields.append(parse_http10_header_field_line(wire[cursor:next_cursor]))
        cursor = next_cursor
