"""One exact HTTP/1.0 response head, without an entity body."""

from __future__ import annotations

from dataclasses import dataclass

from .http10_header_block import parse_http10_header_block
from .http10_header_field_line import Http10HeaderFieldLine
from .http10_status_line import Http10StatusLine, parse_http10_status_line

_CRLF = b"\r\n"


@dataclass(frozen=True, slots=True)
class Http10ResponseHead:
    """Validated status line and ordered HTTP/1.0 header fields."""

    status_line: Http10StatusLine
    headers: tuple[Http10HeaderFieldLine, ...]

    def __post_init__(self) -> None:
        # Check the outer field types before inspecting any tuple members.
        if type(self.status_line) is not Http10StatusLine:
            raise TypeError("status_line must be an exact Http10StatusLine")
        if type(self.headers) is not tuple:
            raise TypeError("headers must be an exact built-in tuple")
        if any(type(header) is not Http10HeaderFieldLine for header in self.headers):
            raise TypeError("headers must contain exact Http10HeaderFieldLine values")


def parse_http10_response_head(wire: bytes) -> Http10ResponseHead:
    """Parse one complete status line and header block, with no body suffix."""
    if type(wire) is not bytes:
        raise TypeError("wire must be an exact built-in bytes value")

    status_end = wire.find(_CRLF)
    if status_end < 0:
        raise ValueError("response head is missing the status-line CRLF")

    status_line_end = status_end + len(_CRLF)
    status_line = parse_http10_status_line(wire[:status_line_end])
    headers = parse_http10_header_block(wire[status_line_end:])
    return Http10ResponseHead(status_line=status_line, headers=headers)
