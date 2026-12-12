"""Tests for the HTTP/1 head parser."""

from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from http1 import (
    Http1ParseError,
    __version__,
    parse_request_head,
    parse_response_head,
)
from http_core import BodyKind, HttpVersion


def test_version_exists() -> None:
    assert __version__ == "0.1.0"


def test_parse_simple_request() -> None:
    parsed = parse_request_head(b"GET / HTTP/1.0\r\nHost: example.com\r\n\r\n")
    assert parsed.head.method == "GET"
    assert parsed.head.target == "/"
    assert parsed.head.version == HttpVersion(1, 0)
    assert parsed.body_kind == BodyKind.none()


def test_parse_post_request_with_content_length() -> None:
    parsed = parse_request_head(
        b"POST /submit HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello"
    )
    assert parsed.body_kind == BodyKind.content_length(5)


def test_parse_response_head() -> None:
    parsed = parse_response_head(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nbody")
    assert parsed.head.status == 200
    assert parsed.head.reason == "OK"
    assert parsed.body_kind == BodyKind.content_length(4)


def test_response_without_length_uses_until_eof() -> None:
    parsed = parse_response_head(b"HTTP/1.0 200 OK\r\nServer: Venture\r\n\r\n")
    assert parsed.body_kind == BodyKind.until_eof()


def test_bodyless_status_codes_ignore_body_headers() -> None:
    parsed = parse_response_head(
        b"HTTP/1.1 204 No Content\r\nContent-Length: 12\r\n\r\n"
    )
    assert parsed.body_kind == BodyKind.none()


def test_accepts_lf_only_and_preserves_duplicate_headers() -> None:
    parsed = parse_response_head(
        b"\nHTTP/1.1 200 OK\nSet-Cookie: a=1\nSet-Cookie: b=2\n\npayload"
    )
    assert [header.value for header in parsed.head.headers] == ["a=1", "b=2"]


def test_invalid_header_raises() -> None:
    try:
        parse_request_head(b"GET / HTTP/1.1\r\nHost example.com\r\n\r\n")
    except Http1ParseError as error:
        assert "invalid HTTP/1 header" in str(error)
    else:
        raise AssertionError("expected Http1ParseError")


def test_invalid_content_length_raises() -> None:
    try:
        parse_response_head(b"HTTP/1.1 200 OK\r\nContent-Length: nope\r\n\r\n")
    except Http1ParseError as error:
        assert "invalid Content-Length" in str(error)
    else:
        raise AssertionError("expected Http1ParseError")


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all http1 tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
