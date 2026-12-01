"""Independent VER05/VER06 assurance for the HTTP/1.0 response head."""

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
    Http10ResponseHead,
    Http10StatusLine,
    parse_http10_header_block,
    parse_http10_response_head,
    parse_http10_status_line,
)

_ROOT = Path(__file__).resolve().parents[4]
_FIXTURE_PATH = (
    _ROOT / "specs/fixtures/historical-web-http10-response-head-v1/vectors.json"
)
_FIXTURE = json.loads(_FIXTURE_PATH.read_text(encoding="utf-8"))
_STATUS_PREFIX = b"HTTP/1.0 "
_CRLF = b"\r\n"
_TCHAR = frozenset(
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&'*+-.^_`|~"
)
_VALUE_OCTETS = frozenset({9, *range(0x20, 0x7F), *range(0x80, 0x100)})


def _model_status_line(wire: bytes) -> tuple[int, bytes] | None:
    """Independent complete HTTP/1.0 status-line grammar."""
    if type(wire) is not bytes or len(wire) < 15:
        return None
    if not wire.startswith(_STATUS_PREFIX) or not wire.endswith(_CRLF):
        return None
    digits = wire[9:12]
    if len(digits) != 3 or any(not 0x30 <= octet <= 0x39 for octet in digits):
        return None
    if wire[12] != 0x20:
        return None
    code = (digits[0] - 48) * 100 + (digits[1] - 48) * 10 + digits[2] - 48
    if not 100 <= code <= 599:
        return None
    reason = wire[13:-2]
    if any(octet not in _VALUE_OCTETS for octet in reason):
        return None
    return code, reason


def _model_header_line(line: bytes) -> tuple[bytes, bytes] | None:
    delimiter = line.find(b":")
    if delimiter <= 0:
        return None
    name, value = line[:delimiter], line[delimiter + 1 :]
    if any(octet not in _TCHAR for octet in name):
        return None
    if any(octet not in _VALUE_OCTETS for octet in value):
        return None
    return name, value


def _model_header_block(wire: bytes) -> tuple[tuple[bytes, bytes], ...] | None:
    if type(wire) is not bytes or not wire.endswith(_CRLF):
        return None
    fields: list[tuple[bytes, bytes]] = []
    cursor = 0
    while cursor < len(wire):
        ending = wire.find(_CRLF, cursor)
        if ending < 0:
            return None
        line = wire[cursor:ending]
        cursor = ending + len(_CRLF)
        if not line:
            return tuple(fields) if cursor == len(wire) else None
        parsed = _model_header_line(line)
        if parsed is None:
            return None
        fields.append(parsed)
    return None


def _model_head(
    wire: bytes,
) -> tuple[int, bytes, tuple[tuple[bytes, bytes], ...]] | None:
    if type(wire) is not bytes:
        return None
    status_end = wire.find(_CRLF)
    if status_end < 0:
        return None
    status_wire = wire[: status_end + len(_CRLF)]
    block_wire = wire[status_end + len(_CRLF) :]
    status = _model_status_line(status_wire)
    block = _model_header_block(block_wire)
    if status is None or block is None:
        return None
    return status[0], status[1], block


def _assert_matches_oracle(wire: bytes) -> None:
    expected = _model_head(wire)
    try:
        actual = parse_http10_response_head(wire)
    except ValueError:
        assert expected is None, (wire, expected)
    else:
        assert expected is not None, wire
        assert type(actual) is Http10ResponseHead
        assert type(actual.status_line) is Http10StatusLine
        assert type(actual.headers) is tuple
        assert all(type(field) is Http10HeaderFieldLine for field in actual.headers)
        observed = (
            actual.status_line.status_code,
            actual.status_line.reason,
            tuple((field.name, field.value) for field in actual.headers),
        )
        assert observed == expected


def _check_fixture() -> None:
    assert set(_FIXTURE) == {"format", "profile", "positive", "negative", "type_errors"}
    assert _FIXTURE["format"] == "historical-web-http10-response-head-v1"
    assert _FIXTURE["profile"] == "http-1.0-response-head-1996"
    assert len(_FIXTURE["positive"]) == 10
    assert len(_FIXTURE["negative"]) == 25
    for row in _FIXTURE["positive"]:
        assert set(row) == {
            "id",
            "wire_hex",
            "status_wire_hex",
            "status_code",
            "reason_hex",
            "headers",
            "rationale",
        }
        wire = bytes.fromhex(row["wire_hex"])
        status_wire = bytes.fromhex(row["status_wire_hex"])
        expected_headers = tuple(
            (bytes.fromhex(field["name_hex"]), bytes.fromhex(field["value_hex"]))
            for field in row["headers"]
        )
        assert type(row["status_code"]) is int
        assert _model_status_line(status_wire) == (
            row["status_code"],
            bytes.fromhex(row["reason_hex"]),
        )
        assert wire.startswith(status_wire)
        assert _model_header_block(wire[len(status_wire) :]) == expected_headers
        assert _model_head(wire) == (
            row["status_code"],
            bytes.fromhex(row["reason_hex"]),
            expected_headers,
        ), row["id"]
    for row in _FIXTURE["negative"]:
        assert set(row) == {"id", "wire_hex"}
        assert _model_head(bytes.fromhex(row["wire_hex"])) is None, row["id"]


def test_shared_vectors_preserve_status_and_all_ordered_header_bytes() -> None:
    _check_fixture()
    for row in _FIXTURE["positive"]:
        wire = bytes.fromhex(row["wire_hex"])
        status_wire = bytes.fromhex(row["status_wire_hex"])
        block_wire = wire[len(status_wire) :]
        actual = parse_http10_response_head(wire)
        expected_status = Http10StatusLine(
            row["status_code"], bytes.fromhex(row["reason_hex"])
        )
        expected_headers = parse_http10_header_block(block_wire)
        assert actual == Http10ResponseHead(expected_status, expected_headers), row[
            "id"
        ]
        assert actual.status_line == parse_http10_status_line(status_wire)
        assert actual.headers == expected_headers

    for row in _FIXTURE["negative"]:
        wire = bytes.fromhex(row["wire_hex"])
        assert _model_head(wire) is None, row["id"]
        with pytest.raises(ValueError):
            parse_http10_response_head(wire)
    for value in _FIXTURE["type_errors"]:
        with pytest.raises(TypeError):
            parse_http10_response_head(value)  # type: ignore[arg-type]


class _BytesSubclass(bytes):
    pass


class _StatusSubclass(Http10StatusLine):
    pass


class _FieldSubclass(Http10HeaderFieldLine):
    pass


def test_parser_requires_exact_builtin_bytes() -> None:
    class Spoofed:
        @property
        def __class__(self) -> type[object]:
            raise AssertionError("the parser must inspect actual type only")

    for wire in (
        bytearray(b"HTTP/1.0 200 OK\r\n\r\n"),
        memoryview(b"HTTP/1.0 200 OK\r\n\r\n"),
        "HTTP/1.0 200 OK\r\n\r\n",
        _BytesSubclass(b"HTTP/1.0 200 OK\r\n\r\n"),
        Spoofed(),
    ):
        with pytest.raises(TypeError):
            parse_http10_response_head(wire)  # type: ignore[arg-type]


def test_result_constructor_type_precedence_nested_invariants_and_freezing() -> None:
    status = Http10StatusLine(200, b"OK")
    field = Http10HeaderFieldLine(b"X", b"y")
    bad_member = object()
    for bad_status, bad_headers in (
        (_StatusSubclass(200, b"OK"), (bad_member,)),
        (object(), (bad_member,)),
        (status, [field]),
        (status, (_FieldSubclass(b"X", b"y"),)),
        (status, (bad_member,)),
    ):
        with pytest.raises(TypeError):
            Http10ResponseHead(bad_status, bad_headers)  # type: ignore[arg-type]

    head = Http10ResponseHead(status, (field,))
    with pytest.raises(FrozenInstanceError):
        head.headers = ()  # type: ignore[misc]
    with pytest.raises(FrozenInstanceError):
        head.status_line.status_code = 404  # type: ignore[misc]
    with pytest.raises(FrozenInstanceError):
        head.headers[0].value = b"changed"  # type: ignore[misc]


def test_finite_status_and_header_block_cross_product() -> None:
    blocks = (
        b"\r\n",
        b"X:a\r\n\r\n",
        b"X:a\r\n",
        b"\r\nx",
        b"X:a\r\n\r\nZ:b\r\n",
    )
    checked = accepted = 0
    for code in range(1000):
        status = b"HTTP/1.0 " + f"{code:03d}".encode("ascii") + b" x\r\n"
        for block in blocks:
            wire = status + block
            _assert_matches_oracle(wire)
            checked += 1
            accepted += 100 <= code <= 599 and block in blocks[:2]
    assert checked == 1000 * len(blocks)
    assert accepted == 500 * 2


def test_status_header_and_final_terminator_seams_exhaust_octets() -> None:
    base_status = b"HTTP/1.0 200 OK\r\n"
    base_block = b"X:v\r\n\r\n"
    checked_status_seam = checked_block_seam = checked_suffix = 0
    for octet in range(256):
        for position in range(2):
            changed = bytearray(b"\r\n")
            changed[position] = octet
            _assert_matches_oracle(base_status[:-2] + bytes(changed) + base_block)
            checked_status_seam += 1

            changed_block = bytearray(b"\r\n")
            changed_block[position] = octet
            _assert_matches_oracle(base_status + b"X:v\r\n" + bytes(changed_block))
            checked_block_seam += 1

        _assert_matches_oracle(base_status + b"\r\n" + bytes((octet,)))
        checked_suffix += 1
    assert checked_status_seam == checked_block_seam == 512
    assert checked_suffix == 256


def test_ver05_raw_and_constructive_response_head_properties() -> None:
    raw_verdict = check_property(
        0x485745423331,
        gen_bytes(0, 160),
        _assert_matches_oracle,
        PbtOptions(num_tests=512, ci=False),
    )
    assert raw_verdict.passed, raw_verdict.message
    assert raw_verdict.cases_run == 512

    reasons = gen_list(gen_choice(sorted(_VALUE_OCTETS)), 0, 20).map(bytes)
    codes = gen_choice(list(range(100, 600)))
    fields = gen_list(
        gen_list(gen_choice(sorted(_TCHAR)), 1, 12)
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
    structured = codes.flat_map(
        lambda code: reasons.flat_map(
            lambda reason: fields.map(lambda headers: (code, reason, headers))
        )
    )

    def construct(case: tuple[int, bytes, list[tuple[bytes, bytes]]]) -> bool:
        code, reason, headers = case
        status = b"HTTP/1.0 " + f"{code:03d}".encode("ascii") + b" " + reason + _CRLF
        block = b"".join(name + b":" + value + _CRLF for name, value in headers) + _CRLF
        expected = (code, reason, tuple(headers))
        return _model_head(status + block) == expected and _assert_returns_expected(
            status + block, expected
        )

    structured_verdict = check_property(
        0x1996_3101,
        structured,
        construct,
        PbtOptions(num_tests=512, ci=False),
    )
    assert structured_verdict.passed, structured_verdict.message
    assert structured_verdict.cases_run == 512


def _assert_returns_expected(
    wire: bytes, expected: tuple[int, bytes, tuple[tuple[bytes, bytes], ...]]
) -> bool:
    actual = parse_http10_response_head(wire)
    observed = (
        actual.status_line.status_code,
        actual.status_line.reason,
        tuple((field.name, field.value) for field in actual.headers),
    )
    return observed == expected


def _fuzz_raw_head(data: bytes) -> None:
    _assert_matches_oracle(data)


def test_ver06_fuzz_raw_response_heads_is_crash_clean() -> None:
    seeds = [
        bytes.fromhex(row["wire_hex"])
        for row in (*_FIXTURE["positive"], *_FIXTURE["negative"])
    ]
    report = fuzz_function(
        _fuzz_raw_head,
        seeds,
        FuzzOptions(max_iterations=2048, seed=0x1996_3102, max_input_len=256),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier != "black-box-uninstrumented"
    assert report.total_edges > 0


def _fuzz_status_and_rows(data: bytes) -> None:
    code = int.from_bytes(data[:2], "big") % 1000 if len(data) >= 2 else 200
    reason = data[2:5]
    status = b"HTTP/1.0 " + f"{code:03d}".encode("ascii") + b" " + reason + _CRLF
    row_atoms = (b"A:x\r\n", b"A:y\r\n", b"\r\n", b"bad\r\n", b"\t\r\n")
    block = b"".join(row_atoms[byte % len(row_atoms)] for byte in data[5:]) + _CRLF
    _assert_matches_oracle(status + block)


def test_ver06_fuzz_composed_status_and_row_histories_is_crash_clean() -> None:
    report = fuzz_function(
        _fuzz_status_and_rows,
        [
            b"",
            b"\x00\xc8",
            b"\x01\xf4OK\x00",
            b"\x00\xc8\x00\x00\x01",
            b"\x00\xc8\x00\x00\x02",
        ],
        FuzzOptions(max_iterations=2048, seed=0x1996_3103, max_input_len=128),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier != "black-box-uninstrumented"
    assert report.total_edges > 0


def test_large_head_preserves_status_reason_and_many_ordered_fields() -> None:
    count = 20_000
    reason = b"r" * 100_000
    status = b"HTTP/1.0 200 " + reason + _CRLF
    block = (
        b"".join(f"X-{index}:v{index}\r\n".encode("ascii") for index in range(count))
        + _CRLF
    )
    head = parse_http10_response_head(status + block)
    assert head.status_line == Http10StatusLine(200, reason)
    assert type(head.headers) is tuple and len(head.headers) == count
    assert head.headers[0] == Http10HeaderFieldLine(b"X-0", b"v0")
    assert head.headers[-1] == Http10HeaderFieldLine(b"X-19999", b"v19999")
