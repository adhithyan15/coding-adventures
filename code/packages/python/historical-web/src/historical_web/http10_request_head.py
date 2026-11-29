"""One exact HTTP/1.0 request head, without an entity body."""

from __future__ import annotations

from dataclasses import dataclass

from .http10_header_block import parse_http10_header_block
from .http10_header_field_line import Http10HeaderFieldLine
from .http10_request_line import (
    Http10RequestLine,
    encode_http10_request_line,
    parse_http10_request_line,
)

_CRLF = b"\r\n"


@dataclass(frozen=True, slots=True)
class Http10RequestHead:
    """A validated HTTP/1.0 request line and ordered header fields."""

    request_line: Http10RequestLine
    headers: tuple[Http10HeaderFieldLine, ...]

    def __post_init__(self) -> None:
        # Check the complete outer shape before validating request-line values.
        if type(self.request_line) is not Http10RequestLine:
            raise TypeError("request_line must be an exact Http10RequestLine")
        if type(self.headers) is not tuple:
            raise TypeError("headers must be an exact built-in tuple")
        if any(type(header) is not Http10HeaderFieldLine for header in self.headers):
            raise TypeError("headers must contain exact Http10HeaderFieldLine values")
        # HWEB08's value record has no constructor validation, so use its public
        # encoder to enforce the same method and target domain for direct values.
        encode_http10_request_line(self.request_line.method, self.request_line.target)


def parse_http10_request_head(wire: bytes) -> Http10RequestHead:
    """Parse one HWEB08 request line and a complete HWEB30 header block."""
    if type(wire) is not bytes:
        raise TypeError("wire must be an exact built-in bytes value")

    line_end = wire.find(_CRLF)
    if line_end < 0 or line_end > len(wire) - len(_CRLF):
        raise ValueError("request head is missing the request-line CRLF")
    request_line_end = line_end + len(_CRLF)

    request_line = parse_http10_request_line(wire[:request_line_end])
    headers = parse_http10_header_block(wire[request_line_end:])
    return Http10RequestHead(request_line=request_line, headers=headers)
