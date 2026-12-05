"""Independent VER05/VER06 assurance for the HTTP/1.0 status-line slice."""

from __future__ import annotations

import json
from dataclasses import FrozenInstanceError
from functools import partial
from itertools import product
from pathlib import Path

from _harness import raises, wrap_test
from coding_adventures_test_bootstrap import (
    FuzzOptions,
    PbtOptions,
    Suite,
    check_property,
    fuzz_function,
    gen_bytes,
    gen_choice,
    gen_list,
)

from historical_web import (
    Http10StatusLine,
    decode_http09_response,
    encode_http10_status_line,
    parse_http10_status_line,
)

_ROOT = Path(__file__).resolve().parents[4]
_FIXTURE_PATH = (
    _ROOT / "specs/fixtures/historical-web-http10-status-line-v1/vectors.json"
)
_FIXTURE = json.loads(_FIXTURE_PATH.read_text(encoding="utf-8"))
_PREFIX = b"HTTP/1.0 "
_SUFFIX = b"\r\n"


def _wire_model(wire: bytes) -> tuple[int, bytes] | None:
    """Recognize the byte grammar directly, without production helpers."""
    if type(wire) is not bytes or len(wire) < 15:
        return None
    if wire[:9] != _PREFIX or wire[-2:] != _SUFFIX:
        return None
    digits = wire[9:12]
    if len(digits) != 3 or any(byte < 0x30 or byte > 0x39 for byte in digits):
        return None
    if wire[12] != 0x20:
        return None
    code = (digits[0] - 48) * 100 + (digits[1] - 48) * 10 + digits[2] - 48
    if code < 100 or code > 599:
        return None
    reason = wire[13:-2]
    if any(byte != 9 and not (32 <= byte <= 255 and byte != 127) for byte in reason):
        return None
    return code, reason


def _assert_wire_oracle(wire: bytes) -> None:
    expected = _wire_model(wire)
    try:
        actual = parse_http10_status_line(wire)
    except ValueError:
        assert expected is None, (wire, expected)
    else:
        assert expected is not None, wire
        assert type(actual) is Http10StatusLine
        assert (actual.status_code, actual.reason) == expected


def _check_fixture_schema() -> None:
    assert set(_FIXTURE) == {
        "schema_version",
        "profile",
        "accepted",
        "invalid_wire",
        "invalid_status_codes",
        "invalid_reason_hex",
    }
    assert type(_FIXTURE["schema_version"]) is int and _FIXTURE["schema_version"] == 1
    assert _FIXTURE["profile"] == "http-1.0-status-line-1996"
    assert _FIXTURE["accepted"] and _FIXTURE["invalid_wire"]
    for row in _FIXTURE["accepted"]:
        assert set(row) == {"id", "status_code", "reason_hex", "wire_hex"}
        assert type(row["id"]) is str and type(row["status_code"]) is int
        reason = bytes.fromhex(row["reason_hex"])
        wire = bytes.fromhex(row["wire_hex"])
        assert _wire_model(wire) == (row["status_code"], reason), row["id"]
    for row in _FIXTURE["invalid_wire"]:
        assert set(row) == {"id", "wire_hex"}
        assert type(row["id"]) is str
        assert _wire_model(bytes.fromhex(row["wire_hex"])) is None, row["id"]
    assert all(type(value) is int for value in _FIXTURE["invalid_status_codes"])
    assert all(type(value) is str for value in _FIXTURE["invalid_reason_hex"])
    assert all(bytes.fromhex(value) for value in _FIXTURE["invalid_reason_hex"])


def test_shared_vectors_replay_exact_values_and_wire_bytes() -> None:
    _check_fixture_schema()
    for row in _FIXTURE["accepted"]:
        reason = bytes.fromhex(row["reason_hex"])
        wire = bytes.fromhex(row["wire_hex"])
        value = Http10StatusLine(row["status_code"], reason)
        assert parse_http10_status_line(wire) == value, row["id"]
        assert encode_http10_status_line(row["status_code"], reason) == wire

    for row in _FIXTURE["invalid_wire"]:
        wire = bytes.fromhex(row["wire_hex"])
        assert _wire_model(wire) is None, row["id"]
        with raises(ValueError):
            parse_http10_status_line(wire)

    for status_code in _FIXTURE["invalid_status_codes"]:
        with raises(ValueError):
            encode_http10_status_line(status_code, b"")
        with raises(ValueError):
            Http10StatusLine(status_code, b"")
    for reason_hex in _FIXTURE["invalid_reason_hex"]:
        reason = bytes.fromhex(reason_hex)
        with raises(ValueError):
            encode_http10_status_line(200, reason)
        with raises(ValueError):
            Http10StatusLine(200, reason)


class _IntSubclass(int):
    pass


class _BytesSubclass(bytes):
    pass


_NON_BYTES_WIRES: list[object] = [
    bytearray(b"HTTP/1.0 200 OK\r\n"),
    memoryview(b"HTTP/1.0 200 OK\r\n"),
    "HTTP/1.0 200 OK\r\n",
    _BytesSubclass(b"HTTP/1.0 200 OK\r\n"),
]
_NON_BUILTIN_STATUS_FIELDS: list[tuple[object, object]] = [
    (True, b"ok"),
    (False, b"ok"),
    (_IntSubclass(200), b"ok"),
    (200, bytearray(b"ok")),
    (200, memoryview(b"ok")),
    (200, "ok"),
    (200, _BytesSubclass(b"ok")),
    (None, b"ok"),
    (200, None),
]


def _check_parser_requires_exact_builtin_bytes(wire: object) -> None:
    with raises(TypeError):
        parse_http10_status_line(wire)  # type: ignore[arg-type]


def _check_encoder_and_record_require_exact_builtin_field_types(
    status_code: object, reason: object
) -> None:
    with raises(TypeError):
        encode_http10_status_line(status_code, reason)  # type: ignore[arg-type]
    with raises(TypeError):
        Http10StatusLine(status_code, reason)  # type: ignore[arg-type]


def test_exact_types_take_precedence_over_invalid_field_values() -> None:
    with raises(TypeError):
        encode_http10_status_line(99, bytearray())  # type: ignore[arg-type]
    with raises(TypeError):
        Http10StatusLine(99, bytearray())  # type: ignore[arg-type]


def test_record_is_frozen_and_preserves_arbitrary_reason_octets() -> None:
    reason = b" \t" + bytes((0xC0, 0xFF)) + b" "
    value = parse_http10_status_line(b"HTTP/1.0 299 " + reason + b"\r\n")
    assert type(value) is Http10StatusLine
    assert value.status_code == 299
    assert value.reason == reason
    assert encode_http10_status_line(value.status_code, value.reason) == (
        b"HTTP/1.0 299 " + reason + b"\r\n"
    )
    with raises(FrozenInstanceError):
        value.status_code = 200  # type: ignore[misc]


def test_exhaustive_three_digit_status_domain() -> None:
    checked = 0
    accepted = 0
    for code in range(1000):
        wire = b"HTTP/1.0 " + f"{code:03d}".encode("ascii") + b" x\r\n"
        _assert_wire_oracle(wire)
        checked += 1
        if 100 <= code <= 599:
            accepted += 1
            assert encode_http10_status_line(code, b"x") == wire
    assert checked == 1000
    assert accepted == 500


def test_exhaustive_reason_octet_sequences_through_length_two() -> None:
    checked = 0
    accepted = 0
    for length in range(3):
        for octets in product(range(256), repeat=length):
            reason = bytes(octets)
            wire = b"HTTP/1.0 200 " + reason + b"\r\n"
            _assert_wire_oracle(wire)
            checked += 1
            if all(byte == 9 or (32 <= byte <= 255 and byte != 127) for byte in reason):
                accepted += 1
                assert encode_http10_status_line(200, reason) == wire
    assert checked == 65_793
    assert accepted == 1 + 224 + 224**2


def test_every_octet_at_each_structural_position() -> None:
    base = bytearray(b"HTTP/1.0 200 x\r\n")
    positions = [*range(9), *range(9, 13), len(base) - 2, len(base) - 1]
    checked = 0
    for offset in positions:
        for octet in range(256):
            candidate = bytearray(base)
            candidate[offset] = octet
            _assert_wire_oracle(bytes(candidate))
            checked += 1
    assert checked == len(positions) * 256


def test_pbt_generated_raw_and_structured_status_lines() -> None:
    raw_verdict = check_property(
        0x485745423233,
        gen_bytes(0, 96),
        _assert_wire_oracle,
        PbtOptions(num_tests=512, ci=False),
    )
    assert raw_verdict.passed, raw_verdict.message
    assert raw_verdict.cases_run == 512

    reasons = gen_list(gen_choice([9, *range(32, 127), *range(128, 256)]), 0, 80).map(
        bytes
    )
    structured = gen_choice(list(range(100, 600))).flat_map(
        lambda code: reasons.map(lambda reason: (code, reason))
    )
    structured_verdict = check_property(
        0x19960501,
        structured,
        lambda pair: (
            parse_http10_status_line(encode_http10_status_line(*pair))
            == Http10StatusLine(*pair)
        ),
        PbtOptions(num_tests=512, ci=False),
    )
    assert structured_verdict.passed, structured_verdict.message
    assert structured_verdict.cases_run == 512


def _fuzz_status_line(wire: bytes) -> None:
    _assert_wire_oracle(wire)
    expected = _wire_model(wire)
    if expected is not None:
        code, reason = expected
        assert encode_http10_status_line(code, reason) == wire
        assert parse_http10_status_line(wire) == Http10StatusLine(code, reason)


def test_ver06_fuzz_independent_status_line_oracle() -> None:
    _check_fixture_schema()
    seeds = [bytes.fromhex(row["wire_hex"]) for row in _FIXTURE["accepted"]]
    seeds.extend(bytes.fromhex(row["wire_hex"]) for row in _FIXTURE["invalid_wire"])
    seeds.extend([b"HTTP/1.0 200 \x80\xff\r\n", b"HTTP/1.0 599 \r\n"])
    options = FuzzOptions(
        max_iterations=4096, seed=0x19960501, max_input_len=256, minimize_budget=0
    )
    assert len(seeds) <= 64
    assert max(map(len, seeds)) <= options.max_input_len
    report = fuzz_function(
        _fuzz_status_line,
        seeds,
        options,
    )
    assert report.iterations == 4096
    assert report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.total_edges > 0
    assert report.admitted_seeds > 0
    assert report.coverage_tier != "black-box-uninstrumented"

    def deliberate_failure(_wire: bytes) -> None:
        raise RuntimeError("negative control")

    control = fuzz_function(
        deliberate_failure,
        [b"HTTP/1.0 200 OK\r\n"],
        FuzzOptions(
            max_iterations=1,
            seed=0x19960502,
            max_input_len=32,
            minimize_budget=0,
        ),
    )
    assert control.crashes
    assert not control.is_clean


def test_http09_plain_body_remains_separate_from_status_lines() -> None:
    body = b"<TITLE>Old Web</TITLE>\r\nplain body"
    assert decode_http09_response(body) == body.decode("ascii")
    with raises(ValueError):
        parse_http10_status_line(body)
    with raises(ValueError):
        parse_http10_status_line(b"HTTP/1.0 200 OK\r\n" + body)


def test_long_reason_is_preserved_and_terminator_is_unambiguous() -> None:
    reason = b"z" * 65_536
    wire = b"HTTP/1.0 200 " + reason + b"\r\n"
    value = parse_http10_status_line(wire)
    assert value == Http10StatusLine(200, reason)
    assert encode_http10_status_line(200, value.reason) == wire
    for malformed in (wire[:-2], wire[:-1], wire + b"x", wire + b"\r\n"):
        with raises(ValueError):
            parse_http10_status_line(malformed)


def register_parametrized(suite: Suite) -> None:
    """Register parametrized HTTP/1.0 status-line cases into ``suite``."""
    mod = __name__
    for idx, wire in enumerate(_NON_BYTES_WIRES):
        suite.add(
            f"{mod}/test_parser_requires_exact_builtin_bytes.{idx}",
            wrap_test(partial(_check_parser_requires_exact_builtin_bytes, wire)),
        )
    for idx, (status_code, reason) in enumerate(_NON_BUILTIN_STATUS_FIELDS):
        suite.add(
            f"{mod}/test_encoder_and_record_require_exact_builtin_field_types.{idx}",
            wrap_test(
                partial(
                    _check_encoder_and_record_require_exact_builtin_field_types,
                    status_code,
                    reason,
                )
            ),
        )
