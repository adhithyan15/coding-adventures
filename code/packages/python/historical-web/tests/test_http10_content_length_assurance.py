"""Independent assurance for the scalar HWEB38 Content-Length profile."""

from __future__ import annotations

import json
import sys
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

from historical_web import parse_http10_content_length

_ROOT = Path(__file__).resolve().parents[4]
_FIXTURE_PATH = (
    _ROOT / "specs/fixtures/historical-web-http10-content-length-v1/vectors.json"
)
_FIXTURE = json.loads(_FIXTURE_PATH.read_text(encoding="utf-8"))
_PROFILE = "http-1.0-content-length-value-1996"
_MAX = (1 << 63) - 1
_ASCII_DIGITS = frozenset(range(0x30, 0x3A))


def _safe_decimal_reference(value: bytes) -> int | None:
    """Use bounded int conversion only after removing zeros and screening width."""
    if type(value) is not bytes:
        return None
    digits = value.strip(b" \t")
    if not digits or any(octet not in _ASCII_DIGITS for octet in digits):
        return None
    significant = digits.lstrip(b"0") or b"0"
    if len(significant) > 19:
        return None
    number = int(significant)
    return number if number <= _MAX else None


def _assert_matches_reference(value: bytes) -> None:
    expected = _safe_decimal_reference(value)
    try:
        actual = parse_http10_content_length(value)
    except ValueError:
        assert expected is None, (value, expected)
    else:
        assert expected is not None, value
        assert type(actual) is int
        assert actual == expected


def _check_fixture_schema() -> None:
    assert set(_FIXTURE) == {"format", "profile", "positive", "negative", "type_errors"}
    assert _FIXTURE["format"] == "historical-web-http10-content-length-v1"
    assert _FIXTURE["profile"] == _PROFILE
    assert len(_FIXTURE["positive"]) == 10
    assert len(_FIXTURE["negative"]) == 17
    assert len(_FIXTURE["type_errors"]) == 6
    for row in _FIXTURE["positive"]:
        assert set(row) == {"id", "value_hex", "expected_decimal"}
        assert type(row["id"]) is str and type(row["expected_decimal"]) is str
        value = bytes.fromhex(row["value_hex"])
        expected = int(row["expected_decimal"])
        assert _safe_decimal_reference(value) == expected, row["id"]
    for row in _FIXTURE["negative"]:
        assert set(row) == {"id", "value_hex"}
        assert type(row["id"]) is str
        assert _safe_decimal_reference(bytes.fromhex(row["value_hex"])) is None


def test_shared_fixture_replay_and_parse_only_boundary() -> None:
    _check_fixture_schema()
    for row in _FIXTURE["positive"]:
        value = bytes.fromhex(row["value_hex"])
        expected = int(row["expected_decimal"])
        assert parse_http10_content_length(value) == expected, row["id"]
        _assert_matches_reference(value)
    for row in _FIXTURE["negative"]:
        with pytest.raises(ValueError):
            parse_http10_content_length(bytes.fromhex(row["value_hex"]))
    assert parse_http10_content_length(b"123") == 123
    with pytest.raises(ValueError):
        parse_http10_content_length(b"Content-Length: 123")


class _BytesSubclass(bytes):
    pass


def test_parser_requires_exact_builtin_bytes_before_value_validation() -> None:
    class Spoofed:
        @property
        def __class__(self) -> type[object]:
            raise AssertionError("the parser must inspect actual type only")

    for value in (
        bytearray(b"7"),
        memoryview(b"7"),
        "7",
        _BytesSubclass(b"7"),
        Spoofed(),
        None,
        7,
    ):
        with pytest.raises(TypeError):
            parse_http10_content_length(value)  # type: ignore[arg-type]


def test_every_octet_at_each_digit_position_and_outer_edge() -> None:
    checked = 0
    for octet in range(256):
        _assert_matches_reference(bytes((octet,)))
        checked += 1
    baseline = bytearray(b"1000000000000000000")
    for position in range(len(baseline)):
        for octet in range(256):
            candidate = bytearray(baseline)
            candidate[position] = octet
            _assert_matches_reference(bytes(candidate))
            checked += 1
    for octet in range(256):
        _assert_matches_reference(bytes((octet,)) + b"7")
        _assert_matches_reference(b"7" + bytes((octet,)))
        checked += 2
    assert checked == 256 + 19 * 256 + 2 * 256


def test_63_bit_boundary_and_all_adjacent_decimal_pairs() -> None:
    prefix = b"92233720368547758"
    checked = 0
    accepted = 0
    for first, second in product(range(10), repeat=2):
        value = prefix + bytes((0x30 + first, 0x30 + second))
        _assert_matches_reference(value)
        checked += 1
        accepted += _safe_decimal_reference(value) is not None
    assert checked == 100
    assert accepted == 8
    assert parse_http10_content_length(str(_MAX).encode("ascii")) == _MAX
    with pytest.raises(ValueError):
        parse_http10_content_length(str(_MAX + 1).encode("ascii"))

    digits = b"9223372036854775807"
    checked_positions = 0
    for position in range(len(digits) - 1):
        for first, second in product(range(10), repeat=2):
            candidate = (
                digits[:position]
                + bytes((48 + first, 48 + second))
                + digits[position + 2 :]
            )
            _assert_matches_reference(candidate)
            checked_positions += 1
    assert checked_positions == 18 * 100


def test_huge_leading_zeroes_and_early_overflow_ignore_int_digit_limit() -> None:
    old_limit = sys.get_int_max_str_digits()
    try:
        sys.set_int_max_str_digits(640)
        max_digits = str(_MAX).encode("ascii")
        assert parse_http10_content_length(b"0" * 20_000 + max_digits) == _MAX
        assert parse_http10_content_length(b"0" * 100_000) == 0
        with pytest.raises(ValueError):
            parse_http10_content_length(b"9" * 100_000)
        with pytest.raises(ValueError):
            parse_http10_content_length(b"0" * 20_000 + str(_MAX + 1).encode("ascii"))
    finally:
        sys.set_int_max_str_digits(old_limit)


def test_only_outer_space_and_horizontal_tab_are_trimmed() -> None:
    for prefix in (b"", b" ", b"\t", b" \t", b"\t "):
        for suffix in (b"", b" ", b"\t", b" \t", b"\t "):
            assert parse_http10_content_length(prefix + b"0042" + suffix) == 42
    for value in (
        b"\n42",
        b"42\n",
        b"\r42",
        b"42\r",
        b"\v42",
        b"42\f",
        b"4 2",
        b"4\t2",
    ):
        with pytest.raises(ValueError):
            parse_http10_content_length(value)


def test_ver05_raw_and_constructive_properties() -> None:
    raw_verdict = check_property(
        0x485745423338,
        gen_bytes(0, 128),
        _assert_matches_reference,
        PbtOptions(num_tests=512, ci=False),
    )
    assert raw_verdict.passed, raw_verdict.message
    assert raw_verdict.cases_run == 512

    numbers = gen_choice([0, 1, 9, 10, 42, 12345, _MAX - 1, _MAX])
    zeroes = gen_list(gen_choice([0x30]), 0, 96).map(bytes)
    digits = numbers.flat_map(
        lambda number: zeroes.map(lambda prefix: prefix + str(number).encode("ascii"))
    )
    whitespace = gen_list(gen_choice([0x20, 0x09]), 0, 12).map(bytes)
    constructive = whitespace.flat_map(
        lambda prefix: digits.flat_map(
            lambda body: whitespace.map(lambda suffix: prefix + body + suffix)
        )
    )
    valid_verdict = check_property(
        0x19961004,
        constructive,
        _assert_matches_reference,
        PbtOptions(num_tests=512, ci=False),
    )
    assert valid_verdict.passed, valid_verdict.message
    assert valid_verdict.cases_run == 512


def _fuzz_raw_value(value: bytes) -> None:
    _assert_matches_reference(value)


def test_ver06_fuzz_raw_values_is_crash_clean() -> None:
    _check_fixture_schema()
    seeds = [
        bytes.fromhex(row["value_hex"])
        for row in (*_FIXTURE["positive"], *_FIXTURE["negative"])
    ]
    report = fuzz_function(
        _fuzz_raw_value,
        seeds,
        FuzzOptions(
            max_iterations=4096, seed=0x19961005, max_input_len=256, minimize_budget=0
        ),
    )
    assert report.iterations == 4096 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.total_edges > 0 and report.admitted_seeds > 0
    assert report.coverage_tier != "black-box-uninstrumented"


def _fuzz_constructed_digits(data: bytes) -> None:
    if not data:
        _assert_matches_reference(b"")
        return
    prefix = b" " if data[0] & 1 else b"\t"
    suffix = b"\t " if data[0] & 2 else b""
    digits = bytes(0x30 + (octet % 10) for octet in data[1:])
    if data[0] & 4 and digits:
        midpoint = len(digits) // 2
        digits = digits[:midpoint] + b"x" + digits[midpoint + 1 :]
    _assert_matches_reference(prefix + digits + suffix)


def test_ver06_fuzz_constructed_decimal_values_is_crash_clean() -> None:
    report = fuzz_function(
        _fuzz_constructed_digits,
        [b"", b"\x00", b"\x01\x09", b"\x02\x09\x09", b"\x04\x01\x02", b"\x07\xff"],
        FuzzOptions(
            max_iterations=4096, seed=0x19961006, max_input_len=128, minimize_budget=0
        ),
    )
    assert report.iterations == 4096 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.total_edges > 0 and report.admitted_seeds > 0
    assert report.coverage_tier != "black-box-uninstrumented"
