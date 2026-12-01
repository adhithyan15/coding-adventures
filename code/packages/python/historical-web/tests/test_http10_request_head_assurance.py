"""Independent VER05/VER06 assurance for the HTTP/1.0 request head."""

from __future__ import annotations

import json
from dataclasses import FrozenInstanceError
from pathlib import Path

import pytest
from coding_adventures_test_bootstrap import (
    FuzzOptions,
    PbtOptions,
    check_property,
    fuzz_function,
    gen_bytes,
    gen_choice,
    gen_list,
)

from historical_web import (
    Http10HeaderFieldLine,
    Http10RequestHead,
    Http10RequestLine,
    parse_http10_header_block,
    parse_http10_request_head,
    parse_http10_request_line,
)

_ROOT = Path(__file__).resolve().parents[4]
_FIXTURE_PATH = (
    _ROOT / "specs/fixtures/historical-web-http10-request-head-v1/vectors.json"
)
_FIXTURE = json.loads(_FIXTURE_PATH.read_text(encoding="utf-8"))
_PROFILE = "http-1.0-request-head-1996"
_CRLF = b"\r\n"
_METHODS = frozenset({b"GET", b"HEAD", b"POST"})
_TARGET_OCTETS = frozenset(
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789/._-"
)
_TOKEN_OCTETS = frozenset(
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&'*+-.^_`|~"
)
_VALUE_OCTETS = frozenset({9, *range(0x20, 0x7F), *range(0x80, 0x100)})


def _model_request_line(wire: bytes) -> tuple[bytes, bytes] | None:
    """Check the complete HWEB08 line grammar without calling its parser."""
    if type(wire) is not bytes or not wire.endswith(_CRLF):
        return None
    content = wire[:-2]
    first_space = content.find(b" ")
    if first_space < 0 or content.find(b" ", first_space + 1) != len(content) - len(
        b" HTTP/1.0"
    ):
        return None
    if not content.endswith(b" HTTP/1.0"):
        return None
    method = content[:first_space]
    target = content[first_space + 1 : -len(b" HTTP/1.0")]
    if method not in _METHODS or not target or target[0] != 0x2F:
        return None
    if any(octet not in _TARGET_OCTETS for octet in target):
        return None
    return method, target


def _model_field_line(line: bytes) -> tuple[bytes, bytes] | None:
    if not line.endswith(_CRLF):
        return None
    content = line[:-2]
    delimiter = content.find(b":")
    if delimiter <= 0:
        return None
    name, value = content[:delimiter], content[delimiter + 1 :]
    if any(octet not in _TOKEN_OCTETS for octet in name):
        return None
    if any(octet not in _VALUE_OCTETS for octet in value):
        return None
    return name, value


def _model_header_block(wire: bytes) -> tuple[tuple[bytes, bytes], ...] | None:
    if type(wire) is not bytes:
        return None
    fields: list[tuple[bytes, bytes]] = []
    cursor = 0
    while cursor < len(wire):
        ending = wire.find(_CRLF, cursor)
        if ending < 0:
            return None
        line = wire[cursor : ending + 2]
        cursor = ending + 2
        if len(line) == 2:
            return tuple(fields) if cursor == len(wire) else None
        parsed = _model_field_line(line)
        if parsed is None:
            return None
        fields.append(parsed)
    return None


def _model_request_head(
    wire: bytes,
) -> tuple[bytes, bytes, tuple[tuple[bytes, bytes], ...]] | None:
    if type(wire) is not bytes:
        return None
    first_crlf = wire.find(_CRLF)
    if first_crlf < 0:
        return None
    request_line = wire[: first_crlf + 2]
    block = wire[first_crlf + 2 :]
    parsed_line = _model_request_line(request_line)
    parsed_block = _model_header_block(block)
    if parsed_line is None or parsed_block is None:
        return None
    return parsed_line[0], parsed_line[1], parsed_block


def _assert_matches_oracle(wire: bytes) -> None:
    expected = _model_request_head(wire)
    try:
        actual = parse_http10_request_head(wire)
    except ValueError:
        assert expected is None, (wire, expected)
    else:
        assert expected is not None, wire
        assert type(actual) is Http10RequestHead
        assert type(actual.request_line) is Http10RequestLine
        assert type(actual.headers) is tuple
        assert all(type(header) is Http10HeaderFieldLine for header in actual.headers)
        observed = (
            actual.request_line.method.encode("ascii"),
            actual.request_line.target.encode("ascii"),
            tuple((header.name, header.value) for header in actual.headers),
        )
        assert observed == expected


def _check_fixture() -> None:
    assert set(_FIXTURE) == {"format", "profile", "positive", "negative", "type_errors"}
    assert _FIXTURE["format"] == "historical-web-http10-request-head-v1"
    assert _FIXTURE["profile"] == _PROFILE
    assert len(_FIXTURE["positive"]) == 8
    assert len(_FIXTURE["negative"]) == 25
    for row in _FIXTURE["positive"]:
        assert set(row) == {"id", "wire_hex", "method", "target", "headers"}
        wire = bytes.fromhex(row["wire_hex"])
        expected = (
            row["method"].encode("ascii"),
            row["target"].encode("ascii"),
            tuple(
                (bytes.fromhex(header["name_hex"]), bytes.fromhex(header["value_hex"]))
                for header in row["headers"]
            ),
        )
        assert _model_request_head(wire) == expected, row["id"]
    for row in _FIXTURE["negative"]:
        assert set(row) == {"id", "wire_hex"}
        assert _model_request_head(bytes.fromhex(row["wire_hex"])) is None, row["id"]


def test_shared_vectors_preserve_request_line_and_ordered_header_bytes() -> None:
    _check_fixture()
    for row in _FIXTURE["positive"]:
        wire = bytes.fromhex(row["wire_hex"])
        split = wire.find(_CRLF) + len(_CRLF)
        request_wire, block_wire = wire[:split], wire[split:]
        actual = parse_http10_request_head(wire)
        assert actual.request_line == parse_http10_request_line(request_wire)
        assert actual.headers == parse_http10_header_block(block_wire)
        assert actual.request_line == Http10RequestLine(row["method"], row["target"])
        assert [
            {"name_hex": field.name.hex(), "value_hex": field.value.hex()}
            for field in actual.headers
        ] == row["headers"]
        _assert_matches_oracle(wire)

    for row in _FIXTURE["negative"]:
        wire = bytes.fromhex(row["wire_hex"])
        assert _model_request_head(wire) is None, row["id"]
        with pytest.raises(ValueError):
            parse_http10_request_head(wire)
    for value in _FIXTURE["type_errors"]:
        with pytest.raises(TypeError):
            parse_http10_request_head(value)  # type: ignore[arg-type]


class _BytesSubclass(bytes):
    pass


class _RequestLineSubclass(Http10RequestLine):
    pass


class _FieldSubclass(Http10HeaderFieldLine):
    pass


class _TupleSubclass(tuple):
    pass


def test_parser_rejects_non_exact_bytes_without_reading_spoofed_type() -> None:
    class Spoofed:
        @property
        def __class__(self) -> type[object]:
            raise AssertionError("must inspect actual type")

    for wire in (
        bytearray(b"GET / HTTP/1.0\r\n\r\n"),
        memoryview(b"GET / HTTP/1.0\r\n\r\n"),
        "GET / HTTP/1.0\r\n\r\n",
        _BytesSubclass(b"GET / HTTP/1.0\r\n\r\n"),
        Spoofed(),
        None,
    ):
        with pytest.raises(TypeError):
            parse_http10_request_head(wire)  # type: ignore[arg-type]


def test_constructor_exact_types_validation_order_and_freezing() -> None:
    valid_line = Http10RequestLine("GET", "/")
    valid_field = Http10HeaderFieldLine(b"X", b"y")
    bad_member = object()
    for line, headers in (
        (_RequestLineSubclass("GET", "/"), (bad_member,)),
        (object(), (bad_member,)),
        (valid_line, [valid_field]),
        (valid_line, _TupleSubclass((valid_field,))),
        (valid_line, (_FieldSubclass(b"X", b"y"),)),
        (valid_line, (bad_member,)),
    ):
        with pytest.raises(TypeError):
            Http10RequestHead(line, headers)  # type: ignore[arg-type]
    for bad_line in (
        Http10RequestLine("PUT", "/"),
        Http10RequestLine("GET", "/a?b"),
        Http10RequestLine("get", "/"),
        Http10RequestLine("GET", ""),
    ):
        with pytest.raises(ValueError):
            Http10RequestHead(bad_line, ())

    head = Http10RequestHead(valid_line, (valid_field,))
    with pytest.raises(FrozenInstanceError):
        head.headers = ()  # type: ignore[misc]
    with pytest.raises(FrozenInstanceError):
        head.request_line.method = "HEAD"  # type: ignore[misc]
    with pytest.raises(FrozenInstanceError):
        head.headers[0].value = b"changed"  # type: ignore[misc]


def test_finite_method_target_and_short_header_domains() -> None:
    blocks = (b"\r\n", b"X:v\r\n\r\n", b"X:\r\n\r\n", b"X:v\r\n")
    checked = accepted = 0
    for method in (b"GET", b"HEAD", b"POST", b"get", b"PUT", b"", b"G" * 4):
        for target_octet in range(256):
            target = b"/" + bytes((target_octet,))
            for block in blocks:
                wire = method + b" " + target + b" HTTP/1.0\r\n" + block
                _assert_matches_oracle(wire)
                checked += 1
                accepted += (
                    method in _METHODS
                    and target_octet in _TARGET_OCTETS
                    and block in blocks[:3]
                )
    assert checked == 7 * 256 * len(blocks)
    assert (
        accepted
        == sum(
            method in _METHODS
            for method in (b"GET", b"HEAD", b"POST", b"get", b"PUT", b"", b"G" * 4)
        )
        * len(_TARGET_OCTETS)
        * 3
    )


def test_first_crlf_request_line_and_header_terminator_seams() -> None:
    base_line = b"GET / HTTP/1.0\r\n"
    base_block = b"X:v\r\n\r\n"
    status_seam = block_seam = terminal_suffix = first_crlf_insertions = 0
    for octet in range(256):
        for position in range(2):
            changed = bytearray(_CRLF)
            changed[position] = octet
            _assert_matches_oracle(base_line[:-2] + bytes(changed) + base_block)
            status_seam += 1

            changed = bytearray(_CRLF)
            changed[position] = octet
            _assert_matches_oracle(base_line + b"X:v" + bytes(changed) + _CRLF)
            block_seam += 1

            changed = bytearray(_CRLF)
            changed[position] = octet
            _assert_matches_oracle(base_line + b"X:v\r\n" + bytes(changed))
            terminal_suffix += 1

        _assert_matches_oracle(base_line + _CRLF + bytes((octet,)))
        terminal_suffix += 1

    for position in range(len(base_line) + 1):
        malformed_first_split = (
            base_line[:position] + _CRLF + base_line[position:] + base_block
        )
        _assert_matches_oracle(malformed_first_split)
        first_crlf_insertions += 1

    assert status_seam == block_seam == 512
    assert terminal_suffix == 768
    assert first_crlf_insertions == len(base_line) + 1


def test_every_octet_in_composed_header_name_and_value() -> None:
    line = b"GET / HTTP/1.0\r\n"
    for octet in range(256):
        _assert_matches_oracle(line + bytes((octet,)) + b":v\r\n\r\n")
        _assert_matches_oracle(line + b"X:" + bytes((octet,)) + b"\r\n\r\n")


def test_raw_and_constructive_ver05_properties() -> None:
    raw_verdict = check_property(
        0x485745423430,
        gen_bytes(0, 192),
        _assert_matches_oracle,
        PbtOptions(num_tests=512, ci=False),
    )
    assert raw_verdict.passed, raw_verdict.message
    assert raw_verdict.cases_run == 512

    methods = gen_choice([b"GET", b"HEAD", b"POST"])
    paths = gen_list(gen_choice(sorted(_TARGET_OCTETS)), 0, 16).map(bytes)
    fields = gen_list(
        gen_list(gen_choice(sorted(_TOKEN_OCTETS)), 1, 8)
        .map(bytes)
        .flat_map(
            lambda name: (
                gen_list(gen_choice(sorted(_VALUE_OCTETS)), 0, 16)
                .map(bytes)
                .map(lambda value: (name, value))
            )
        ),
        0,
        8,
    )
    constructive = methods.flat_map(
        lambda method: paths.flat_map(
            lambda path: fields.map(lambda headers: (method, path, headers))
        )
    )

    def construct(case: tuple[bytes, bytes, list[tuple[bytes, bytes]]]) -> bool:
        method, tail, headers = case
        target = b"/" + tail
        line = method + b" " + target + b" HTTP/1.0\r\n"
        block = (
            b"".join(name + b":" + value + b"\r\n" for name, value in headers) + _CRLF
        )
        wire = line + block
        expected = (method, target, tuple(headers))
        if _model_request_head(wire) != expected:
            return False
        actual = parse_http10_request_head(wire)
        return actual.request_line == Http10RequestLine(
            method.decode(), target.decode()
        ) and tuple((field.name, field.value) for field in actual.headers) == tuple(
            headers
        )

    valid_verdict = check_property(
        0x1996_4001,
        constructive,
        construct,
        PbtOptions(num_tests=512, ci=False),
    )
    assert valid_verdict.passed, valid_verdict.message
    assert valid_verdict.cases_run == 512


def _fuzz_raw_head(data: bytes) -> None:
    _assert_matches_oracle(data)


def test_ver06_fuzz_raw_request_heads_crash_clean() -> None:
    seeds = [
        bytes.fromhex(row["wire_hex"])
        for row in (*_FIXTURE["positive"], *_FIXTURE["negative"])
    ]
    report = fuzz_function(
        _fuzz_raw_head,
        seeds,
        FuzzOptions(max_iterations=2048, seed=0x1996_4002, max_input_len=512),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier != "black-box-uninstrumented"
    assert report.total_edges > 0


def _fuzz_request_head_components(data: bytes) -> None:
    method = (b"GET", b"HEAD", b"POST")[data[0] % 3] if data else b"GET"
    target = b"/" + bytes(
        octet for octet in data[1:8] if octet in _TARGET_OCTETS and octet != ord("/")
    )
    atoms = (b"X:y\r\n", b"X:z\r\n", b"\r\n", b"bad\r\n", b"\tvalue\r\n")
    rows = b"".join(atoms[octet % len(atoms)] for octet in data[8:]) + _CRLF
    _assert_matches_oracle(method + b" " + target + b" HTTP/1.0\r\n" + rows)


def test_ver06_fuzz_constructed_head_components_crash_clean() -> None:
    report = fuzz_function(
        _fuzz_request_head_components,
        [b"", b"\x00", b"\x01abc", b"\x02path\x00\x01", b"\x00\x00\x02"],
        FuzzOptions(max_iterations=2048, seed=0x1996_4003, max_input_len=128),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier != "black-box-uninstrumented"
    assert report.total_edges > 0


def test_large_request_head_preserves_long_target_and_ordered_fields() -> None:
    target = b"/" + b"a" * 100_000
    line = b"GET " + target + b" HTTP/1.0\r\n"
    rows = (
        b"".join(f"X-{index}:v{index}\r\n".encode() for index in range(10_000)) + _CRLF
    )
    head = parse_http10_request_head(line + rows)
    assert head.request_line == Http10RequestLine("GET", target.decode("ascii"))
    assert type(head.headers) is tuple and len(head.headers) == 10_000
    assert head.headers[0] == Http10HeaderFieldLine(b"X-0", b"v0")
    assert head.headers[-1] == Http10HeaderFieldLine(b"X-9999", b"v9999")
