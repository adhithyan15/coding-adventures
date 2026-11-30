"""Independent VER05/VER06 assurance for the HTTP/1.0 field-line slice."""

from __future__ import annotations

import json
from dataclasses import FrozenInstanceError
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
    parse_http10_header_field_line,
    parse_http10_status_line,
)

_ROOT = Path(__file__).resolve().parents[4]
_FIXTURE_PATH = (
    _ROOT / "specs/fixtures/historical-web-http10-header-field-line-v1/vectors.json"
)
_FIXTURE = json.loads(_FIXTURE_PATH.read_text(encoding="utf-8"))
_TCHAR_PUNCTUATION = frozenset(b"!#$%&'*+-.^_`|~")
_TCHAR = (
    frozenset(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789")
    | _TCHAR_PUNCTUATION
)
_VALUE_OCTETS = frozenset({0x09, *range(0x20, 0x7F), *range(0x80, 0x100)})
_CRLF = b"\r\n"


def _model_parse(wire: bytes) -> tuple[bytes, bytes] | None:
    """Recognize the complete grammar directly, without production helpers."""
    if type(wire) is not bytes or len(wire) < 4 or not wire.endswith(_CRLF):
        return None
    content = wire[:-2]
    delimiter = content.find(b":")
    if delimiter <= 0:
        return None
    name, value = content[:delimiter], content[delimiter + 1 :]
    if any(octet not in _TCHAR for octet in name):
        return None
    if any(octet not in _VALUE_OCTETS for octet in value):
        return None
    return name, value


def _assert_matches_oracle(wire: bytes) -> None:
    expected = _model_parse(wire)
    try:
        actual = parse_http10_header_field_line(wire)
    except ValueError:
        assert expected is None, (wire, expected)
    else:
        assert expected is not None, wire
        assert type(actual) is Http10HeaderFieldLine
        assert (actual.name, actual.value) == expected


def _check_fixture_schema() -> None:
    assert set(_FIXTURE) == {"format", "profile", "positive", "negative", "type_errors"}
    assert _FIXTURE["format"] == "historical-web-http10-header-field-line-v1"
    assert _FIXTURE["profile"] == "http-1.0-header-field-line-1996"
    assert len(_FIXTURE["positive"]) == 15
    assert len(_FIXTURE["negative"]) == 33
    for row in _FIXTURE["positive"]:
        assert set(row) == {"id", "wire_hex", "name_hex", "value_hex", "rationale"}
        assert type(row["id"]) is str and type(row["rationale"]) is str
        wire = bytes.fromhex(row["wire_hex"])
        name = bytes.fromhex(row["name_hex"])
        value = bytes.fromhex(row["value_hex"])
        assert _model_parse(wire) == (name, value), row["id"]
    for row in _FIXTURE["negative"]:
        assert set(row) == {"id", "wire_hex"}
        assert type(row["id"]) is str
        assert _model_parse(bytes.fromhex(row["wire_hex"])) is None, row["id"]


def test_shared_vectors_replay_exact_fields_and_atomic_errors() -> None:
    _check_fixture_schema()
    for row in _FIXTURE["positive"]:
        wire = bytes.fromhex(row["wire_hex"])
        expected = Http10HeaderFieldLine(
            bytes.fromhex(row["name_hex"]), bytes.fromhex(row["value_hex"])
        )
        actual = parse_http10_header_field_line(wire)
        assert type(actual) is Http10HeaderFieldLine
        assert actual == expected, row["id"]
        assert _model_parse(wire) == (actual.name, actual.value)

    for row in _FIXTURE["negative"]:
        wire = bytes.fromhex(row["wire_hex"])
        assert _model_parse(wire) is None, row["id"]
        with pytest.raises(ValueError):
            parse_http10_header_field_line(wire)

    for value in _FIXTURE["type_errors"]:
        with pytest.raises(TypeError):
            parse_http10_header_field_line(value)  # type: ignore[arg-type]


def test_empty_name_is_rejected_and_first_colon_alone_delimits() -> None:
    with pytest.raises(ValueError):
        parse_http10_header_field_line(b":value\r\n")
    observed = parse_http10_header_field_line(b"A::\r\n")
    assert observed == Http10HeaderFieldLine(b"A", b":")
    assert parse_http10_header_field_line(b"A:::B:C\r\n") == (
        Http10HeaderFieldLine(b"A", b"::B:C")
    )


class _BytesSubclass(bytes):
    pass


def test_parser_requires_exact_builtin_bytes_before_wire_validation() -> None:
    class Spoofed:
        @property
        def __class__(self) -> type[object]:
            raise AssertionError("the parser must inspect actual type only")

    for wire in (
        bytearray(b"A:x\r\n"),
        memoryview(b"A:x\r\n"),
        "A:x\r\n",
        _BytesSubclass(b"A:x\r\n"),
        Spoofed(),
    ):
        with pytest.raises(TypeError):
            parse_http10_header_field_line(wire)  # type: ignore[arg-type]


def test_record_types_precede_value_validation_and_fields_are_immutable() -> None:
    for name, value in (
        (bytearray(b"bad name"), b"\x00"),
        (b"bad name", bytearray(b"\x00")),
        (_BytesSubclass(b"A"), b"x"),
        (b"A", _BytesSubclass(b"x")),
    ):
        with pytest.raises(TypeError):
            Http10HeaderFieldLine(name, value)  # type: ignore[arg-type]
    for name, value in ((b"", b"x"), (b"Bad Name", b"x"), (b"A", b"\x00")):
        with pytest.raises(ValueError):
            Http10HeaderFieldLine(name, value)

    record = Http10HeaderFieldLine(b"X-Test", b" \tvalue\xff")
    assert type(record) is Http10HeaderFieldLine
    assert record.name == b"X-Test" and record.value == b" \tvalue\xff"
    with pytest.raises(FrozenInstanceError):
        record.value = b"changed"  # type: ignore[misc]


def test_exhaustive_single_octet_name_and_value_domains() -> None:
    checked_names = accepted_names = 0
    checked_values = accepted_values = 0
    for octet in range(256):
        name_wire = bytes((octet,)) + b":x\r\n"
        _assert_matches_oracle(name_wire)
        checked_names += 1
        accepted_names += octet in _TCHAR

        value_wire = b"A:" + bytes((octet,)) + b"\r\n"
        _assert_matches_oracle(value_wire)
        checked_values += 1
        accepted_values += octet in _VALUE_OCTETS
    assert checked_names == checked_values == 256
    assert accepted_names == len(_TCHAR)
    assert accepted_values == len(_VALUE_OCTETS)


def test_exhaustive_short_name_and_value_pair_domains() -> None:
    checked_names = checked_values = 0
    accepted_names = accepted_values = 0
    for first, second in product(range(256), repeat=2):
        name_pair_wire = bytes((first, second)) + b":z\r\n"
        _assert_matches_oracle(name_pair_wire)
        checked_names += 1
        accepted_names += _model_parse(name_pair_wire) is not None

        value_pair_wire = b"A:" + bytes((first, second)) + b"\r\n"
        _assert_matches_oracle(value_pair_wire)
        checked_values += 1
        accepted_values += all(octet in _VALUE_OCTETS for octet in (first, second))
    assert checked_names == checked_values == 256**2
    assert accepted_names > 0 and accepted_values == len(_VALUE_OCTETS) ** 2


def test_value_octets_match_the_hweb23_text_rule_exhaustively() -> None:
    for octet in range(256):
        field_value = bytes((octet,))
        field_wire = b"X:" + field_value + _CRLF
        status_wire = b"HTTP/1.0 200 " + field_value + _CRLF
        expected = octet in _VALUE_OCTETS
        try:
            field = parse_http10_header_field_line(field_wire)
        except ValueError:
            assert not expected
        else:
            assert expected and field.value == field_value
        try:
            status = parse_http10_status_line(status_wire)
        except ValueError:
            assert not expected
        else:
            assert expected and status.reason == field_value


def test_ver05_raw_and_constructive_properties() -> None:
    raw_verdict = check_property(
        0x485745423239,
        gen_bytes(0, 96),
        _assert_matches_oracle,
        PbtOptions(num_tests=512, ci=False),
    )
    assert raw_verdict.passed, raw_verdict.message
    assert raw_verdict.cases_run == 512

    names = gen_list(gen_choice(sorted(_TCHAR)), 1, 20).map(bytes)
    values = gen_list(gen_choice(sorted(_VALUE_OCTETS)), 0, 32).map(bytes)
    fields = names.flat_map(lambda name: values.map(lambda value: (name, value)))
    structured_verdict = check_property(
        0x1996_2901,
        fields,
        lambda pair: (
            parse_http10_header_field_line(pair[0] + b":" + pair[1] + _CRLF)
            == Http10HeaderFieldLine(*pair)
        ),
        PbtOptions(num_tests=512, ci=False),
    )
    assert structured_verdict.passed, structured_verdict.message
    assert structured_verdict.cases_run == 512


def _fuzz_raw_wire(data: bytes) -> None:
    _assert_matches_oracle(data)


def test_ver06_fuzz_raw_wire_is_crash_clean() -> None:
    seeds = [
        bytes.fromhex(row["wire_hex"])
        for row in (*_FIXTURE["positive"], *_FIXTURE["negative"])
    ]
    report = fuzz_function(
        _fuzz_raw_wire,
        seeds,
        FuzzOptions(max_iterations=2048, seed=0x1996_2902, max_input_len=128),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier != "black-box-uninstrumented"
    assert report.total_edges > 0


def _fuzz_split_field(data: bytes) -> None:
    if data:
        midpoint = data[0] % (len(data))
        remainder = data[1:]
        midpoint = min(midpoint, len(remainder))
        name, value = remainder[:midpoint], remainder[midpoint:]
    else:
        name, value = b"", b""
    _assert_matches_oracle(name + b":" + value + _CRLF)


def test_ver06_fuzz_constructed_field_parts_is_crash_clean() -> None:
    report = fuzz_function(
        _fuzz_split_field,
        [b"\x01Aword", b"\x01A\xff", b"\x00x", b"\x02A:\t", b"\x00"],
        FuzzOptions(max_iterations=2048, seed=0x1996_2903, max_input_len=128),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier != "black-box-uninstrumented"
    assert report.total_edges > 0


def test_long_name_and_value_preserve_bytes_without_trimming() -> None:
    name = b"N" * 100_000
    value = b" \t" + b"v" * 100_000 + b" \t"
    wire = name + b":" + value + _CRLF
    assert parse_http10_header_field_line(wire) == Http10HeaderFieldLine(name, value)
