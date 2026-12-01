"""Versioned HTTP wire and HTML parsing profiles for the early Web."""

from .html2_decimal_references_1995 import decode_html2_decimal_references_1995
from .html2_document_shell_1995 import parse_html2_document_shell_1995
from .html2_lists_1995 import parse_html2_lists_1995
from .html2_paragraphs_1995 import parse_html2_paragraphs_1995
from .html_tags_1992 import Element, Node, parse_html_tags_1992
from .http09 import decode_http09_response, encode_http09_request, parse_http09_request
from .http10_content_length import parse_http10_content_length
from .http10_header_block import parse_http10_header_block
from .http10_header_field_line import (
    Http10HeaderFieldLine,
    parse_http10_header_field_line,
)
from .http10_request_head import Http10RequestHead, parse_http10_request_head
from .http10_request_line import (
    Http10RequestLine,
    encode_http10_request_line,
    parse_http10_request_line,
)
from .http10_response_head import Http10ResponseHead, parse_http10_response_head
from .http10_status_line import (
    Http10StatusLine,
    encode_http10_status_line,
    parse_http10_status_line,
)

__all__ = [
    "Element",
    "Http10HeaderFieldLine",
    "Http10RequestHead",
    "Http10RequestLine",
    "Http10ResponseHead",
    "Http10StatusLine",
    "Node",
    "decode_http09_response",
    "decode_html2_decimal_references_1995",
    "encode_http09_request",
    "encode_http10_request_line",
    "encode_http10_status_line",
    "parse_html_tags_1992",
    "parse_html2_document_shell_1995",
    "parse_html2_paragraphs_1995",
    "parse_html2_lists_1995",
    "parse_http09_request",
    "parse_http10_request_head",
    "parse_http10_request_line",
    "parse_http10_status_line",
    "parse_http10_content_length",
    "parse_http10_header_block",
    "parse_http10_header_field_line",
    "parse_http10_response_head",
]
