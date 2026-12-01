"""Independent VER05/VER06 assurance for RFC 1866 decimal references."""

from __future__ import annotations

import json
import sys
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

from historical_web import decode_html2_decimal_references_1995

_ROOT = Path(__file__).resolve().parents[4]
_FIXTURE_PATH = (
    _ROOT / "specs/fixtures/historical-web-html2-decimal-references-v1/vectors.json"
)
_FIXTURE = json.loads(_FIXTURE_PATH.read_text(encoding="utf-8"))
_PROFILE = "html2-decimal-references-1995"
_SGML_NAME_CONTINUATION = frozenset(
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.-"
)
_ASSIGNED = frozenset({9, 10, 13, *range(32, 127), *range(160, 256)})
_ASCII_DIGITS = frozenset("0123456789")


def _reference_decode(source: str) -> str | None:
    """Decode recognized references independently with a bounded reference model."""
    output: list[str] = []
    cursor = 0
    while cursor < len(source):
        opening = source.find("&#", cursor)
        if opening < 0:
            output.append(source[cursor:])
            break
        output.append(source[cursor:opening])
        digit_start = opening + 2
        if digit_start >= len(source) or source[digit_start] not in _ASCII_DIGITS:
            output.append("&#")
            cursor = digit_start
            continue

        end = digit_start
        while end < len(source) and source[end] in _ASCII_DIGITS:
            end += 1
        digits = source[digit_start:end].lstrip("0") or "0"
        # A decimal value beyond three significant digits cannot be in 0..255.
        if len(digits) > 3:
            return None
        position = int(digits)

        if end < len(source) and source[end] == ";":
            end += 1
        elif end < len(source) and source[end] in _SGML_NAME_CONTINUATION:
            return None

        if position not in _ASSIGNED:
            return None
        output.append(chr(position))
        cursor = end
    return "".join(output)


def _assert_matches_reference(source: str) -> None:
    expected = _reference_decode(source)
    try:
        actual = decode_html2_decimal_references_1995(source)
    except ValueError:
        assert expected is None, (source, expected)
    else:
        assert expected is not None, source
        assert type(actual) is str
        assert actual == expected


def _check_fixture() -> None:
    assert set(_FIXTURE) == {
        "format",
        "profile",
        "positive",
        "negative",
        "type_errors",
        "xml_comparison",
    }
    assert _FIXTURE["format"] == "historical-web-html2-decimal-references-v1"
    assert _FIXTURE["profile"] == _PROFILE
    assert len(_FIXTURE["positive"]) == 16
    assert len(_FIXTURE["negative"]) == 14
    assert len(_FIXTURE["type_errors"]) == 6
    assert all(type(source) is not str for source in _FIXTURE["type_errors"])
    for row in _FIXTURE["positive"]:
        assert set(row) == {"id", "source", "expected"}
        assert type(row["source"]) is str and type(row["expected"]) is str
        assert _reference_decode(row["source"]) == row["expected"], row["id"]
    for row in _FIXTURE["negative"]:
        assert set(row) == {"id", "source", "error"}
        assert row["error"] == "ValueError"
        assert _reference_decode(row["source"]) is None, row["id"]
    # XML behavior is recorded for historical comparison only. This package
    # does not invoke XML01 or conflate its grammar with RFC 1866's profile.
    assert len(_FIXTURE["xml_comparison"]) == 3
    assert _FIXTURE["xml_comparison"] == [
        {
            "id": "xml-requires-semicolon",
            "source": "&#65",
            "html_expected": "A",
            "xml_behavior": "not well formed: semicolon is required",
        },
        {
            "id": "xml-hex-reference-is-separate",
            "source": "&#x41;",
            "html_expected": "&#x41;",
            "xml_behavior": "decodes hexadecimal reference to A",
        },
        {
            "id": "xml-unicode-domain-is-separate",
            "source": "&#256;",
            "html_error": "ValueError",
            "xml_behavior": "decodes decimal Unicode reference to U+0100",
        },
    ]


def test_shared_vectors_pin_exact_decoded_text_and_errors() -> None:
    _check_fixture()
    for row in _FIXTURE["positive"]:
        assert decode_html2_decimal_references_1995(row["source"]) == row["expected"], (
            row["id"]
        )
        _assert_matches_reference(row["source"])
    for row in _FIXTURE["negative"]:
        with pytest.raises(ValueError):
            decode_html2_decimal_references_1995(row["source"])


def test_every_shared_type_error_value_is_rejected() -> None:
    _check_fixture()
    for source in _FIXTURE["type_errors"]:
        with pytest.raises(TypeError):
            decode_html2_decimal_references_1995(source)  # type: ignore[arg-type]


class _StringSubclass(str):
    pass


def test_parser_requires_exact_builtin_str_before_content_validation() -> None:
    class Spoofed:
        @property
        def __class__(self) -> type[object]:
            raise AssertionError("the parser must inspect the actual input type")

    for source in (
        _StringSubclass("&#65;"),
        b"&#65;",
        bytearray(b"&#65;"),
        memoryview(b"&#65;"),
        Spoofed(),
        None,
        65,
    ):
        with pytest.raises(TypeError):
            decode_html2_decimal_references_1995(source)  # type: ignore[arg-type]


def test_all_256_html_document_character_positions() -> None:
    checked = assigned = unused = 0
    for position in range(256):
        for source in (f"&#{position};", f"&#{position}"):
            _assert_matches_reference(source)
            if position in _ASSIGNED:
                assert decode_html2_decimal_references_1995(source) == chr(position)
                assigned += 1
            else:
                with pytest.raises(ValueError):
                    decode_html2_decimal_references_1995(source)
                unused += 1
            checked += 1
    assert checked == 512
    assert assigned == 388
    assert unused == 124


def test_all_ascii_sgml_follower_classes_and_maximal_digit_runs() -> None:
    checked = ambiguous = accepted = 0
    for follower in range(128):
        char = chr(follower)
        if char in _ASCII_DIGITS:
            # A digit extends the maximal run: &#1N! is value 10 through 19.
            position = 10 + follower - ord("0")
            source = "&#1" + char + "!"
            expected = chr(position) + "!" if position in _ASSIGNED else None
        else:
            source = "&#65" + char
            if char in _SGML_NAME_CONTINUATION:
                expected = None
                ambiguous += 1
            elif char == ";":
                expected = "A"
            else:
                expected = "A" + char
        assert _reference_decode(source) == expected, (follower, source, expected)
        if expected is None:
            with pytest.raises(ValueError):
                decode_html2_decimal_references_1995(source)
        else:
            assert decode_html2_decimal_references_1995(source) == expected
            accepted += 1
        checked += 1
    assert checked == 128
    assert ambiguous == 54
    assert accepted == 66


def test_maximum_decimal_position_and_arbitrarily_long_zero_prefixes() -> None:
    old_limit = sys.get_int_max_str_digits()
    try:
        sys.set_int_max_str_digits(640)
        for zero_count in (0, 1, 10, 10_000, 100_000):
            source = "&#" + "0" * zero_count + "255;"
            assert decode_html2_decimal_references_1995(source) == "ÿ"
        with pytest.raises(ValueError):
            decode_html2_decimal_references_1995("&#" + "0" * 100_000 + "256;")
        with pytest.raises(ValueError):
            decode_html2_decimal_references_1995("&#" + "9" * 100_000 + ";")
        with pytest.raises(ValueError):
            decode_html2_decimal_references_1995("&#256")
    finally:
        sys.set_int_max_str_digits(old_limit)


def test_unicode_followers_raw_text_markup_and_scripted_one_pass_cases() -> None:
    for follower in ("é", "\u0301", "\u00a0", "雪", "🛰️", "\U0010ffff"):
        source = "before &#65" + follower + " after"
        assert (
            decode_html2_decimal_references_1995(source)
            == "before A" + follower + " after"
        )
        _assert_matches_reference(source)

    decomposed = "before &#65;e\u0301"
    assert decode_html2_decimal_references_1995(decomposed) == "before Ae\u0301"
    _assert_matches_reference(decomposed)

    cases = {
        "&#9;\t&#10;\n&#13;\r": "\t\t\n\n\r\r",
        "<P>&#60;\r\n&#62;</P>": "<P><\r\n></P>",
        "&#38;#60;": "&#60;",
        "&#65;middle&#66/end": "AmiddleB/end",
        "&amp; &lt; &#x41; &#X41;": "&amp; &lt; &#x41; &#X41;",
        "ordinary & and &# and &#word;": "ordinary & and &# and &#word;",
        "&#65;X &#66!": "AX B!",
    }
    for source, expected in cases.items():
        assert decode_html2_decimal_references_1995(source) == expected
        _assert_matches_reference(source)


def test_raw_and_constructive_ver05_properties() -> None:
    raw = gen_bytes(0, 256).map(lambda value: value.decode("latin-1"))
    raw_verdict = check_property(
        0x485745423432,
        raw,
        _assert_matches_reference,
        PbtOptions(num_tests=512, ci=False),
    )
    assert raw_verdict.passed, raw_verdict.message
    assert raw_verdict.cases_run == 512

    zeroes = gen_list(gen_choice(["0"]), 0, 80).map("".join)
    numbers = gen_choice(["0", "9", "10", "13", "32", "65", "126", "160", "255", "256"])
    suffixes = gen_choice([";", "", "!", "/", "é", "x", ".", "-"])
    constructive = zeroes.flat_map(
        lambda prefix: numbers.flat_map(
            lambda number: suffixes.map(lambda suffix: "&#" + prefix + number + suffix)
        )
    )
    constructive_verdict = check_property(
        0x1996_4201,
        constructive,
        _assert_matches_reference,
        PbtOptions(num_tests=512, ci=False),
    )
    assert constructive_verdict.passed, constructive_verdict.message
    assert constructive_verdict.cases_run == 512


def _fuzz_raw_source(data: bytes) -> None:
    _assert_matches_reference(data.decode("latin-1"))


def test_ver06_fuzz_raw_sources_is_crash_clean() -> None:
    _check_fixture()
    seeds = [
        row["source"].encode("utf-8")
        for row in (*_FIXTURE["positive"], *_FIXTURE["negative"])
    ]
    report = fuzz_function(
        _fuzz_raw_source,
        seeds,
        FuzzOptions(max_iterations=2048, seed=0x1996_4202, max_input_len=512),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier in {"sys.monitoring", "sys.settrace"}
    assert report.total_edges > 0 and report.admitted_seeds > 0


def _fuzz_constructed_reference(data: bytes) -> None:
    if not data:
        _assert_matches_reference("&#")
        return
    values = (0, 9, 10, 13, 31, 32, 65, 126, 127, 159, 160, 255, 256, 1114111)
    value = values[data[0] % len(values)]
    zero_count = data[0] % 32
    digits = "0" * zero_count + str(value)
    if len(data) > 1:
        follower_classes = (";", "", "!", "A", "0", ".", "-", "é")
        follower = follower_classes[data[1] % len(follower_classes)]
    else:
        follower = ";"
    prefix = "prefix" if data[0] & 1 else ""
    suffix = "tail" if data[0] & 2 else ""
    _assert_matches_reference(prefix + "&#" + digits + follower + suffix)


def test_ver06_fuzz_constructed_reference_states_is_crash_clean() -> None:
    seeds = [
        b"",
        b"\x00\x00",
        b"\x01\x02",
        b"\x03\x03",
        b"\x04\x04",
        b"\x05\x05",
        b"\x06\x06",
        b"\x07\x07",
    ]
    report = fuzz_function(
        _fuzz_constructed_reference,
        seeds,
        FuzzOptions(max_iterations=2048, seed=0x1996_4203, max_input_len=96),
    )
    assert report.iterations == 2048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier in {"sys.monitoring", "sys.settrace"}
    assert report.total_edges > 0 and report.admitted_seeds > 0
