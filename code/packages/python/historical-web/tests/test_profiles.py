"""Shared fixture profile tests for historical-web."""

from __future__ import annotations

import json
from dataclasses import asdict
from functools import partial
from pathlib import Path
from typing import Any

from _harness import raises, wrap_test
from coding_adventures_test_bootstrap import Suite

from historical_web import (
    decode_http09_response,
    encode_http09_request,
    parse_html_tags_1992,
    parse_http09_request,
)

VECTORS = json.loads(
    (
        Path(__file__).resolve().parents[4]
        / "specs/fixtures/historical-web-v1/vectors.json"
    ).read_text(encoding="utf-8")
)
HTTP = VECTORS["http-0.9"]


def portable_tree(source: str) -> list[Any]:
    return [
        node if isinstance(node, str) else asdict(node)
        for node in parse_html_tags_1992(source)
    ]


def _check_request(vector: dict[str, Any]) -> None:
    wire = bytes.fromhex(vector["wire_hex"])
    address = vector["address"]
    assert parse_http09_request(wire) == address
    assert (
        encode_http09_request(address)
        == wire.removesuffix(b"\n").rstrip(b"\r") + b"\r\n"
    )


def _check_invalid_address(address: str) -> None:
    with raises(ValueError, match="document address"):
        encode_http09_request(address)


def _check_invalid_request(wire_hex: str) -> None:
    with raises(ValueError, match="request line"):
        parse_http09_request(bytes.fromhex(wire_hex))


def _check_response(vector: dict[str, Any]) -> None:
    assert decode_http09_response(bytes.fromhex(vector["wire_hex"])) == vector["body"]


def _check_invalid_response(wire_hex: str) -> None:
    with raises(UnicodeDecodeError):
        decode_http09_response(bytes.fromhex(wire_hex))


def _check_document(vector: dict[str, Any]) -> None:
    assert portable_tree(vector["source"]) == vector["tree"]


def _check_early_web_exchange(exchange: dict[str, Any]) -> None:
    request = encode_http09_request(exchange["address"])
    assert request == bytes.fromhex(exchange["request_hex"])
    assert parse_http09_request(request) == exchange["address"]
    body = decode_http09_response(bytes.fromhex(exchange["response_hex"]))
    assert portable_tree(body) == exchange["tree"]


def test_deep_unmatched_end_tags_do_not_change_scope() -> None:
    """Unmatched tags after deep nesting remain harmless and linear-time."""
    source = "<A>" * 2_000 + "</TITLE>" * 2_000 + "tail"
    tree = parse_html_tags_1992(source)
    current = tree[0]
    for _ in range(1_999):
        assert current.tag == "a"
        current = current.children[0]
    assert current.tag == "a"
    assert current.children == ["tail"]


def register_parametrized(suite: Suite) -> None:
    """Register all JSON fixture vector cases into ``suite``."""
    mod = __name__
    for idx, vector in enumerate(HTTP["requests"]):
        suite.add(
            f"{mod}/test_request.{idx}",
            wrap_test(partial(_check_request, vector)),
        )
    for idx, address in enumerate(HTTP["invalid_addresses"]):
        suite.add(
            f"{mod}/test_invalid_address.{idx}",
            wrap_test(partial(_check_invalid_address, address)),
        )
    for idx, wire_hex in enumerate(HTTP["invalid_request_hex"]):
        suite.add(
            f"{mod}/test_invalid_request.{idx}",
            wrap_test(partial(_check_invalid_request, wire_hex)),
        )
    for idx, vector in enumerate(HTTP["responses"]):
        suite.add(
            f"{mod}/test_response.{idx}",
            wrap_test(partial(_check_response, vector)),
        )
    for idx, wire_hex in enumerate(HTTP["invalid_response_hex"]):
        suite.add(
            f"{mod}/test_invalid_response.{idx}",
            wrap_test(partial(_check_invalid_response, wire_hex)),
        )
    for idx, vector in enumerate(VECTORS["html-tags-1992"]):
        suite.add(
            f"{mod}/test_document.{idx}",
            wrap_test(partial(_check_document, vector)),
        )
    for idx, exchange in enumerate(VECTORS["exchanges"]):
        suite.add(
            f"{mod}/test_early_web_exchange.{idx}",
            wrap_test(partial(_check_early_web_exchange, exchange)),
        )
