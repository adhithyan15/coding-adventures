"""Independent VER05/VER06 assurance for the HTTP/1.0 header block."""

from __future__ import annotations

import json
from itertools import product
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
    parse_http10_header_block,
    parse_http10_header_field_line,
)

_ROOT = Path(__file__).resolve().parents[4]
_FIXTURE_PATH = (
    _ROOT / "specs/fixtures/historical-web-http10-header-block-v1/vectors.json"
)
_FIXTURE = json.loads(_FIXTURE_PATH.read_text(encoding="utf-8"))
_TCHAR = frozenset(
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&'*+-.^_`|~"
)
_VALUE_OCTETS = frozenset({9, *range(0x20, 0x7F), *range(0x80, 0x100)})
_CRLF = b"\r\n"


def _model_field_line(line: bytes) -> tuple[bytes, bytes] | None:
    """Recognize one HWEB29 line body without calling its implementation."""
    delimiter = line.find(b":")
    if delimiter <= 0:
        return None
    name, value = line[:delimiter], line[delimiter + 1 :]
    if any(octet not in _TCHAR for octet in name):
        return None
    if any(octet not in _VALUE_OCTETS for octet in value):
        return None
    return name, value


def _model_block(wire: bytes) -> tuple[tuple[bytes, bytes], ...] | None:
    """Scan complete physical rows and require one terminal empty row."""
    if type(wire) is not bytes or not wire.endswith(_CRLF):
        return None
    rows: list[tuple[bytes, bytes]] = []
    cursor = 0
    while cursor < len(wire):
        ending = wire.find(_CRLF, cursor)
        if ending < 0:
            return None
        line = wire[cursor:ending]
        cursor = ending + len(_CRLF)
        if not line:
            return tuple(rows) if cursor == len(wire) else None
        field = _model_field_line(line)
        if field is None:
            return None
        rows.append(field)
    return None


def _assert_matches_oracle(wire: bytes) -> None:
    expected = _model_block(wire)
    try:
        actual = parse_http10_header_block(wire)
    except ValueError:
        assert expected is None, (wire, expected)
    else:
        assert expected is not None, wire
        assert type(actual) is tuple
        assert all(type(field) is Http10HeaderFieldLine for field in actual)
        assert tuple((field.name, field.value) for field in actual) == expected


def _check_fixture() -> None:
    assert set(_FIXTURE) == {"format", "profile", "positive", "negative", "type_errors"}
    assert _FIXTURE["format"] == "historical-web-http10-header-block-v1"
    assert _FIXTURE["profile"] == "http-1.0-header-block-1996"
    assert len(_FIXTURE["positive"]) == 12
    assert len(_FIXTURE["negative"]) == 24
    for row in _FIXTURE["positive"]:
        assert set(row) == {"id", "wire_hex", "fields", "rationale"}
        wire = bytes.fromhex(row["wire_hex"])
        expected = tuple(
            (bytes.fromhex(field["name_hex"]), bytes.fromhex(field["value_hex"]))
            for field in row["fields"]
        )
        assert type(row["id"]) is str and type(row["rationale"]) is str
        assert _model_block(wire) == expected, row["id"]
    for row in _FIXTURE["negative"]:
        assert set(row) == {"id", "wire_hex"}
        assert _model_block(bytes.fromhex(row["wire_hex"])) is None, row["id"]


def test_shared_vectors_replay_order_duplicates_and_exact_values() -> None:
    _check_fixture()
    for row in _FIXTURE["positive"]:
        wire = bytes.fromhex(row["wire_hex"])
        actual = parse_http10_header_block(wire)
        expected = tuple(
            Http10HeaderFieldLine(
                bytes.fromhex(field["name_hex"]),
                bytes.fromhex(field["value_hex"]),
            )
            for field in row["fields"]
        )
        assert type(actual) is tuple
        assert actual == expected, row["id"]
        assert _model_block(wire) == tuple(
            (field.name, field.value) for field in actual
        )
        assert all(
            parse_http10_header_field_line(line) == field
            for line, field in zip(_wire_lines(wire), actual, strict=True)
        )

    for row in _FIXTURE["negative"]:
        wire = bytes.fromhex(row["wire_hex"])
        assert _model_block(wire) is None, row["id"]
        with pytest.raises(ValueError):
            parse_http10_header_block(wire)
    for value in _FIXTURE["type_errors"]:
        with pytest.raises(TypeError):
            parse_http10_header_block(value)  # type: ignore[arg-type]


def _wire_lines(wire: bytes) -> list[bytes]:
    """Return only nonempty physical rows before the mandatory blank row."""
    lines = wire.split(_CRLF)
    assert lines[-1] == lines[-2] == b""
    return [line + _CRLF for line in lines[:-2]]


class _BytesSubclass(bytes):
    pass


def test_parser_requires_exact_builtin_bytes() -> None:
    class Spoofed:
        @property
        def __class__(self) -> type[object]:
            raise AssertionError("the parser must inspect actual type only")

    for wire in (
        bytearray(b"\r\n"),
        memoryview(b"\r\n"),
        "\r\n",
        _BytesSubclass(b"\r\n"),
        Spoofed(),
    ):
        with pytest.raises(TypeError):
            parse_http10_header_block(wire)  # type: ignore[arg-type]


def test_empty_block_and_atomic_late_failure() -> None:
    assert parse_http10_header_block(b"\r\n") == ()
    partial = b"A:x\r\nB:y\r\n"
    malformed = partial + b"bad line\r\n\r\n"
    assert _model_block(malformed) is None
    with pytest.raises(ValueError):
        parse_http10_header_block(malformed)


def test_exhaustive_short_physical_row_histories() -> None:
    row_atoms = (
        b"A:x\r\n",
        b"A:y\r\n",
        b"a:X\r\n",
        b"X:\r\n",
        b"\r\n",
        b"bad\r\n",
        b"\t\r\n",
        b"A:\x00\r\n",
    )
    checked = 0
    for length in range(6):
        for history in product(row_atoms, repeat=length):
            wire = b"".join(history) + _CRLF
            _assert_matches_oracle(wire)
            checked += 1
    assert checked == sum(len(row_atoms) ** length for length in range(6))


def test_all_value_octets_and_terminator_positions() -> None:
    checked_values = checked_terminators = checked_after_end = 0
    for octet in range(256):
        wire = b"X:" + bytes((octet,)) + _CRLF + _CRLF
        _assert_matches_oracle(wire)
        checked_values += 1

        for position in range(2):
            terminator = bytearray(_CRLF)
            terminator[position] = octet
            _assert_matches_oracle(b"X:v\r\n" + bytes(terminator))
            checked_terminators += 1

        _assert_matches_oracle(_CRLF + bytes((octet,)))
        checked_after_end += 1

    assert checked_values == checked_after_end == 256
    assert checked_terminators == 2 * 256


def test_ver05_raw_and_constructive_block_properties() -> None:
    raw_verdict = check_property(
        0x485745423330,
        gen_bytes(0, 128),
        _assert_matches_oracle,
        PbtOptions(num_tests=512, ci=False),
    )
    assert raw_verdict.passed, raw_verdict.message
    assert raw_verdict.cases_run == 512

    names = gen_list(gen_choice(sorted(_TCHAR)), 1, 16).map(bytes)
    values = gen_list(gen_choice(sorted(_VALUE_OCTETS)), 0, 24).map(bytes)
    fields = names.flat_map(lambda name: values.map(lambda value: (name, value)))
    histories = gen_list(fields, 0, 12)

    def construct(records: list[tuple[bytes, bytes]]) -> bool:
        wire = b"".join(name + b":" + value + _CRLF for name, value in records) + _CRLF
        expected = tuple(Http10HeaderFieldLine(name, value) for name, value in records)
        return parse_http10_header_block(wire) == expected

    structured_verdict = check_property(
        0x1996_3001,
        histories,
        construct,
        PbtOptions(num_tests=512, ci=False),
    )
    assert structured_verdict.passed, structured_verdict.message
    assert structured_verdict.cases_run == 512


def _fuzz_raw_block(data: bytes) -> None:
    _assert_matches_oracle(data)


def test_ver06_fuzz_raw_blocks_is_crash_clean() -> None:
    seeds = [
        bytes.fromhex(row["wire_hex"])
        for row in (*_FIXTURE["positive"], *_FIXTURE["negative"])
    ]
    report = fuzz_function(
        _fuzz_raw_block,
        seeds,
        FuzzOptions(max_iterations=2048, seed=0x1996_3002, max_input_len=256),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier != "black-box-uninstrumented"
    assert report.total_edges > 0


def _fuzz_row_history(data: bytes) -> None:
    row_atoms = (b"A:x\r\n", b"A:y\r\n", b"\r\n", b"bad\r\n", b"\t\r\n")
    wire = b"".join(row_atoms[byte % len(row_atoms)] for byte in data) + _CRLF
    _assert_matches_oracle(wire)


def test_ver06_fuzz_row_histories_is_crash_clean() -> None:
    report = fuzz_function(
        _fuzz_row_history,
        [b"", b"\x00", b"\x00\x01", b"\x02", b"\x03\x04"],
        FuzzOptions(max_iterations=2048, seed=0x1996_3003, max_input_len=128),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier != "black-box-uninstrumented"
    assert report.total_edges > 0


def test_large_ordered_field_block_preserves_all_records() -> None:
    count = 20_000
    wire = (
        b"".join(f"X-{index}:v{index}\r\n".encode("ascii") for index in range(count))
        + _CRLF
    )
    fields = parse_http10_header_block(wire)
    assert type(fields) is tuple and len(fields) == count
    assert fields[0] == Http10HeaderFieldLine(b"X-0", b"v0")
    assert fields[-1] == Http10HeaderFieldLine(b"X-19999", b"v19999")
