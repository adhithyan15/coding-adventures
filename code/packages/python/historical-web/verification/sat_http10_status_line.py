"""Bounded SAT model for the HWEB23 HTTP/1.0 status-line byte grammar."""

from __future__ import annotations

import importlib
import os
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

_PREFIX = b"HTTP/1.0 "
_SUFFIX = b" \r\n"
_CODE_DIR = Path(__file__).resolve().parents[4]
_REPO_DIR = _CODE_DIR.parent
sys.path.insert(0, str(_CODE_DIR / "packages/python/historical-web/src"))

historical_web = importlib.import_module("historical_web")
Http10StatusLine = historical_web.Http10StatusLine
encode_http10_status_line = historical_web.encode_http10_status_line
parse_http10_status_line = historical_web.parse_http10_status_line


class CNF:
    """Small DIMACS builder for fixed-width status-line bytes."""

    def __init__(self) -> None:
        self.variable_count = 0
        self.clauses: list[tuple[int, ...]] = []

    def variable(self) -> int:
        self.variable_count += 1
        return self.variable_count

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def dimacs(self) -> str:
        lines = [f"p cnf {self.variable_count} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _fixed_byte(formula: CNF, bits: tuple[int, ...], value: int) -> None:
    for bit, variable in enumerate(bits):
        formula.clause(variable if value & (1 << bit) else -variable)


def _not_byte(bits: tuple[int, ...], value: int) -> tuple[int, ...]:
    """Clause false only when `bits` encode `value`."""
    return tuple(
        -variable if value & (1 << bit) else variable
        for bit, variable in enumerate(bits)
    )


def _constrain_byte_set(
    formula: CNF, bits: tuple[int, ...], allowed: range | frozenset[int]
) -> None:
    accepted = set(allowed)
    for value in range(256):
        if value not in accepted:
            formula.clause(*_not_byte(bits, value))


def _status_line_model(
    *,
    code: bytes = b"200",
    reason: bytes = b"",
    digit_guard: bool = True,
    class_guard: bool = True,
    reason_guard: bool = True,
) -> CNF:
    if len(code) != 3:
        raise ValueError("bounded status code must have exactly three bytes")
    line_length = len(_PREFIX) + 3 + len(_SUFFIX) + len(reason)
    formula = CNF()
    wire = tuple(
        tuple(formula.variable() for _ in range(8)) for _ in range(line_length)
    )

    for position, value in enumerate(_PREFIX):
        _fixed_byte(formula, wire[position], value)
    code_start = len(_PREFIX)
    for position, value in enumerate(code):
        bits = wire[code_start + position]
        if digit_guard:
            _constrain_byte_set(formula, bits, range(ord("0"), ord("9") + 1))
        if class_guard and position == 0:
            _constrain_byte_set(formula, bits, range(ord("1"), ord("5") + 1))
        _fixed_byte(formula, bits, value)

    reason_start = code_start + 3 + 1
    _fixed_byte(formula, wire[code_start + 3], 0x20)
    if reason_guard:
        # RFC TEXT excludes CTLs and DEL but includes LWS. HWEB23 preserves
        # HT and all 0x20..0xff bytes other than DEL; CR and LF are CTLs.
        allowed_reason = frozenset({0x09, *range(0x20, 0x7F), *range(0x80, 0x100)})
        for bits in wire[reason_start : reason_start + len(reason)]:
            _constrain_byte_set(formula, bits, allowed_reason)
    for position, value in enumerate(reason):
        _fixed_byte(formula, wire[reason_start + position], value)

    terminator_start = reason_start + len(reason)
    _fixed_byte(formula, wire[terminator_start], 0x0D)
    _fixed_byte(formula, wire[terminator_start + 1], 0x0A)
    return formula


def _solve(formula: CNF) -> str:
    bridge = Path(__file__).with_name("go_sat")
    go = os.environ.get("HWEB_GO", "go")
    result = subprocess.run(
        [go, "run", "."],
        cwd=bridge,
        input=formula.dimacs(),
        text=True,
        capture_output=True,
        check=True,
        timeout=45,
    )
    return result.stdout.strip().upper()


def _expect(label: str, formula: CNF, expected: str) -> None:
    actual = _solve(formula)
    if actual != expected:
        raise AssertionError(f"{label}: solver returned {actual}, expected {expected}")


def _expect_value_error(label: str, operation: Callable[[], object]) -> None:
    try:
        operation()
    except ValueError:
        return
    raise AssertionError(f"{label}: expected ValueError")


def _expect_equal(label: str, actual: object, expected: object) -> None:
    if actual != expected:
        raise AssertionError(f"{label}: got {actual!r}, expected {expected!r}")


def _check_committed_source() -> None:
    relative = (
        "code/packages/python/historical-web/src/historical_web/http10_status_line.py"
    )
    path = _REPO_DIR / relative
    committed = subprocess.run(
        ["git", "show", f"HEAD:{relative}"],
        cwd=_REPO_DIR,
        capture_output=True,
        check=True,
    ).stdout
    if path.read_bytes() != committed:
        raise RuntimeError("status-line source differs from committed HEAD")


def _public_api_probe() -> tuple[int, int, int]:
    """Replay complete finite code and single-octet domains on the public API."""
    _check_committed_source()
    code_cases = 0
    for status_code in range(1000):
        code = f"{status_code:03d}".encode("ascii")
        wire = _PREFIX + code + _SUFFIX
        valid = 100 <= status_code <= 599
        if valid:
            expected = Http10StatusLine(status_code=status_code, reason=b"")
            parsed = parse_http10_status_line(wire)
            encoded = encode_http10_status_line(status_code, b"")
            _expect_equal(f"status code {status_code:03d} parse", parsed, expected)
            _expect_equal(f"status code {status_code:03d} encode", encoded, wire)
            _expect_equal(
                f"status code {status_code:03d} roundtrip",
                parse_http10_status_line(encoded),
                parsed,
            )
        else:
            _expect_value_error(
                f"parse status code {status_code:03d}",
                lambda wire=wire: parse_http10_status_line(wire),
            )
            _expect_value_error(
                f"encode status code {status_code}",
                lambda status_code=status_code: encode_http10_status_line(
                    status_code, b""
                ),
            )
            _expect_value_error(
                f"construct status code {status_code}",
                lambda status_code=status_code: Http10StatusLine(status_code, b""),
            )
        code_cases += 1

    reason_cases = 0
    for octet in range(256):
        reason = bytes((octet,))
        wire = _PREFIX + b"200 " + reason + b"\r\n"
        valid = octet == 0x09 or (0x20 <= octet <= 0xFF and octet != 0x7F)
        if valid:
            expected = Http10StatusLine(status_code=200, reason=reason)
            parsed = parse_http10_status_line(wire)
            encoded = encode_http10_status_line(200, reason)
            _expect_equal(f"reason octet 0x{octet:02x} parse", parsed, expected)
            _expect_equal(f"reason octet 0x{octet:02x} encode", encoded, wire)
            _expect_equal(
                f"reason octet 0x{octet:02x} roundtrip",
                parse_http10_status_line(encoded),
                parsed,
            )
        else:
            _expect_value_error(
                f"parse reason octet 0x{octet:02x}",
                lambda wire=wire: parse_http10_status_line(wire),
            )
            _expect_value_error(
                f"encode reason octet 0x{octet:02x}",
                lambda reason=reason: encode_http10_status_line(200, reason),
            )
            _expect_value_error(
                f"construct reason octet 0x{octet:02x}",
                lambda reason=reason: Http10StatusLine(200, reason),
            )
        reason_cases += 1

    phrases = (
        b"",
        b"  leading and trailing  ",
        b"\tHT stays exact\t",
        b"\x80\xff extension bytes",
        b"A\rB",
        b"A\nB",
    )
    phrase_cases = 0
    for reason in phrases:
        wire = _PREFIX + b"418 " + reason + b"\r\n"
        valid = all(
            octet == 0x09 or (0x20 <= octet <= 0xFF and octet != 0x7F)
            for octet in reason
        )
        if valid:
            expected = Http10StatusLine(status_code=418, reason=reason)
            _expect_equal(
                f"composed phrase {reason!r} parse",
                parse_http10_status_line(wire),
                expected,
            )
            _expect_equal(
                f"composed phrase {reason!r} encode",
                encode_http10_status_line(418, reason),
                wire,
            )
        else:
            _expect_value_error(
                f"parse composed reason {reason!r}",
                lambda wire=wire: parse_http10_status_line(wire),
            )
            _expect_value_error(
                f"encode composed reason {reason!r}",
                lambda reason=reason: encode_http10_status_line(418, reason),
            )
        phrase_cases += 1
    return code_cases, reason_cases, phrase_cases


def run() -> None:
    queries: list[tuple[str, CNF, str]] = [
        (
            "empty reason and fixed framing",
            _status_line_model(code=b"204", reason=b""),
            "SAT",
        ),
        (
            "extension status with HT and high octet reason",
            _status_line_model(code=b"418", reason=b"\tX\x80"),
            "SAT",
        ),
        ("upper status boundary", _status_line_model(code=b"599"), "SAT"),
        (
            "non-ASCII-digit status is rejected",
            _status_line_model(code=b"4A8"),
            "UNSAT",
        ),
        (
            "digit mutant accepts non-digit status",
            _status_line_model(code=b"4A8", digit_guard=False),
            "SAT",
        ),
        (
            "600 outside teaching status domain",
            _status_line_model(code=b"600"),
            "UNSAT",
        ),
        (
            "class-range mutant accepts 600",
            _status_line_model(code=b"600", class_guard=False),
            "SAT",
        ),
    ]
    for invalid in (0x00, 0x0A, 0x0D, 0x7F):
        label = f"reason byte 0x{invalid:02x} is rejected"
        queries.append(
            (label, _status_line_model(code=b"200", reason=bytes((invalid,))), "UNSAT")
        )
        queries.append(
            (
                f"reason-filter mutant accepts 0x{invalid:02x}",
                _status_line_model(
                    code=b"200", reason=bytes((invalid,)), reason_guard=False
                ),
                "SAT",
            )
        )

    for label, formula, expected in queries:
        _expect(label, formula, expected)

    code_cases, reason_cases, phrase_cases = _public_api_probe()

    print(
        "Go CDCL bounded HWEB23 status-line model: exact HTTP/1.0 prefix, "
        "3 ASCII digits, SP, bounded reason bytes, terminal CRLF."
    )
    print("SAT: empty reason, extension 418 with HT/high octet, and status 599.")
    print(
        "UNSAT: non-digit status, code 600, and reason NUL/LF/CR/DEL "
        "under the teaching guards."
    )
    print(
        "Negative controls: SAT when digit, 100–599 class, or reason-octet "
        "guard is weakened."
    )
    print(
        "Scope: byte-language model for reason lengths 0–3; finite public API "
        "replay is separate evidence, not a global source proof."
    )
    print(
        "Committed public API replay: "
        f"{code_cases} code spellings, {reason_cases} reason octets, "
        f"and {phrase_cases} composed reason witnesses passed."
    )


if __name__ == "__main__":
    run()
