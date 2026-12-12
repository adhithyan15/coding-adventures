"""Source-linked finite replay and bounded SAT for HWEB38 values.

The API probe covers octet classes and long decimal spellings. SAT models
small byte classes plus finite exact accumulator cases at the signed 64-bit
boundary; it does not prove arbitrary-length execution by the Python source.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
SOURCE = PACKAGE / "src/historical_web/http10_content_length.py"
SOURCE_RELATIVE = (
    "code/packages/python/historical-web/src/historical_web/http10_content_length.py"
)
SOURCE_SHA256 = "119bb540350f1a069acae83f1aca8f8a11789a45a06f11bdc95e350ccc9358fa"
MAX_CONTENT_LENGTH = (1 << 63) - 1
MAX_QUOTIENT, MAX_LAST_DIGIT = divmod(MAX_CONTENT_LENGTH, 10)
sys.path.insert(0, str(PACKAGE / "src"))

from historical_web.http10_content_length import (  # noqa: E402
    parse_http10_content_length,
)


class CNF:
    """Small DIMACS builder for the repository Go CDCL bridge."""

    def __init__(self) -> None:
        self.count = 0
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        self.count += 1
        return self.count

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def dimacs(self) -> str:
        lines = [f"p cnf {self.count} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _exactly_one(formula: CNF, variables: tuple[int, ...]) -> None:
    formula.clause(*variables)
    for index, left in enumerate(variables):
        for right in variables[index + 1 :]:
            formula.clause(-left, -right)


def _byte_model(value: int, allowed: frozenset[int]) -> CNF:
    formula = CNF()
    bits = tuple(formula.var() for _ in range(8))
    for bit, variable in enumerate(bits):
        formula.clause(variable if value & (1 << bit) else -variable)
    for candidate in range(256):
        if candidate not in allowed:
            formula.clause(
                *tuple(
                    -variable if candidate & (1 << bit) else variable
                    for bit, variable in enumerate(bits)
                )
            )
    return formula


def _value_class_model(value: int, *, allowed: frozenset[int]) -> CNF:
    """A byte at one declared grammar position under its octet class."""
    return _byte_model(value, allowed)


def _overflow_model(accumulator: int, digit: int, *, guard: bool = True) -> CNF:
    """Finite final multiply/add step around MAX//10 and MAX%10."""
    accumulators = (MAX_QUOTIENT, MAX_QUOTIENT + 1)
    formula = CNF()
    accum_choices = tuple(formula.var() for _ in accumulators)
    digit_choices = tuple(formula.var() for _ in range(10))
    _exactly_one(formula, accum_choices)
    _exactly_one(formula, digit_choices)
    formula.clause(accum_choices[accumulators.index(accumulator)])
    formula.clause(digit_choices[digit])

    if guard:
        for acc_index, acc in enumerate(accumulators):
            for next_digit in range(10):
                # acc <= (MAX-digit)//10 is true exactly at q with d<=7.
                safe = acc == MAX_QUOTIENT and next_digit <= MAX_LAST_DIGIT
                if not safe:
                    formula.clause(
                        -accum_choices[acc_index], -digit_choices[next_digit]
                    )
    return formula


def _overflow_equivalence_model(*, require_mismatch: bool) -> CNF:
    """Compare guard and exact arithmetic over 30 boundary candidates.

    Write MAX = 10q+r. Any accumulator a<q fits for every decimal digit; any
    a>q exceeds MAX for every digit; at a=q, exactly digits d<=r fit. The
    three adjacent accumulator classes capture each side of the guard edge.
    """
    accumulators = (MAX_QUOTIENT - 1, MAX_QUOTIENT, MAX_QUOTIENT + 1)
    cases = tuple(
        (accumulator, digit) for accumulator in accumulators for digit in range(10)
    )
    formula = CNF()
    choices = tuple(formula.var() for _ in cases)
    _exactly_one(formula, choices)
    guard_ok = formula.var()
    arithmetic_ok = formula.var()
    for choice, (accumulator, digit) in zip(choices, cases, strict=True):
        guard_accepts = accumulator <= (MAX_CONTENT_LENGTH - digit) // 10
        arithmetic_fits = accumulator * 10 + digit <= MAX_CONTENT_LENGTH
        formula.clause(-choice, guard_ok if guard_accepts else -guard_ok)
        formula.clause(-choice, arithmetic_ok if arithmetic_fits else -arithmetic_ok)
    if require_mismatch:
        formula.clause(guard_ok, arithmetic_ok)
        formula.clause(-guard_ok, -arithmetic_ok)
    else:
        formula.clause(-guard_ok, arithmetic_ok)
        formula.clause(guard_ok, -arithmetic_ok)
    return formula


def _solve(formula: CNF) -> str:
    bridge = PACKAGE / "verification/go_sat"
    result = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "."],
        cwd=bridge,
        input=formula.dimacs(),
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    return result.stdout.strip().upper()


def _expect(label: str, formula: CNF, expected: str) -> None:
    actual = _solve(formula)
    if actual != expected:
        raise RuntimeError(f"{label}: solver returned {actual}, expected {expected}")


def _source_pin() -> None:
    committed = subprocess.run(
        ["git", "show", f"HEAD:{SOURCE_RELATIVE}"],
        cwd=REPO,
        capture_output=True,
        check=True,
    ).stdout
    current = SOURCE.read_bytes()
    if current != committed:
        raise RuntimeError("HWEB38 parser differs from committed HEAD")
    actual = hashlib.sha256(current).hexdigest()
    if actual != SOURCE_SHA256:
        raise RuntimeError(f"HWEB38 source hash mismatch: {actual}")


def _expect_value_error(label: str, value: bytes) -> None:
    try:
        parse_http10_content_length(value)
    except ValueError:
        return
    raise RuntimeError(f"{label}: expected ValueError")


def _api_probe() -> int:
    _source_pin()
    checked = 0
    digits = frozenset(range(0x30, 0x3A))
    trim = frozenset({0x09, 0x20})
    for octet in range(256):
        value = bytes((octet,))
        if octet in digits:
            expected = octet - 0x30
            if parse_http10_content_length(value) != expected:
                raise RuntimeError(f"single digit 0x{octet:02x} decoded incorrectly")
        else:
            _expect_value_error(f"single octet 0x{octet:02x}", value)
        checked += 1

        padded = bytes((octet,)) + b"7" + bytes((octet,))
        if octet in trim:
            if parse_http10_content_length(padded) != 7:
                raise RuntimeError(f"outer whitespace 0x{octet:02x} rejected")
        elif octet in digits:
            if parse_http10_content_length(padded) != 101 * (octet - 0x30) + 70:
                raise RuntimeError(f"outer digit 0x{octet:02x} decoded incorrectly")
        else:
            _expect_value_error(f"outer byte 0x{octet:02x}", padded)
        checked += 1

        internal = b"1" + bytes((octet,)) + b"2"
        if octet in digits:
            if parse_http10_content_length(internal) != 102 + (octet - 0x30) * 10:
                raise RuntimeError(f"internal digit 0x{octet:02x} decoded incorrectly")
        else:
            _expect_value_error(f"internal octet 0x{octet:02x}", internal)
        checked += 1

    for invalid in (
        b"",
        b" ",
        b"\t\t",
        b"+1",
        b"-1",
        b"1 2",
        b"1\t2",
        b"1,2",
        b"1.0",
        b"\v1\f",
    ):
        _expect_value_error("invalid spelling", invalid)
        checked += 1
    for valid, expected in (
        (b"0", 0),
        (b"000000", 0),
        (b"  \t0012\t ", 12),
        (str(MAX_CONTENT_LENGTH).encode("ascii"), MAX_CONTENT_LENGTH),
        (b"0" * 10000 + str(MAX_CONTENT_LENGTH).encode("ascii"), MAX_CONTENT_LENGTH),
        (b"0" * 5000 + b"1", 1),
    ):
        if parse_http10_content_length(valid) != expected:
            raise RuntimeError(f"accepted value {valid[:32]!r} decoded incorrectly")
        checked += 1
    _expect_value_error("one above signed 64-bit maximum", b"9223372036854775808")
    checked += 1
    _expect_value_error("long significant overflow", b"9" * 10000)
    checked += 1
    for wrong_type in (None, "1", bytearray(b"1")):
        try:
            parse_http10_content_length(wrong_type)  # type: ignore[arg-type]
        except TypeError:
            checked += 1
        else:
            raise RuntimeError(f"accepted wrong exact type {type(wrong_type)}")

    class BytesSubclass(bytes):
        pass

    try:
        parse_http10_content_length(BytesSubclass(b"1"))
    except TypeError:
        checked += 1
    else:
        raise RuntimeError("accepted bytes subclass")
    return checked


def run() -> None:
    api_checks = _api_probe()
    digit_set = frozenset(range(0x30, 0x3A))
    trim_set = frozenset({0x09, 0x20})
    controls = (
        ("ASCII digit class", _value_class_model(ord("8"), allowed=digit_set), "SAT"),
        (
            "letter rejected as digit",
            _value_class_model(ord("A"), allowed=digit_set),
            "UNSAT",
        ),
        (
            "digit-class mutant",
            _value_class_model(ord("A"), allowed=frozenset({*digit_set, ord("A")})),
            "SAT",
        ),
        ("SP outer trim class", _value_class_model(0x20, allowed=trim_set), "SAT"),
        ("HT outer trim class", _value_class_model(0x09, allowed=trim_set), "SAT"),
        (
            "VT excluded from outer trim",
            _value_class_model(0x0B, allowed=trim_set),
            "UNSAT",
        ),
        (
            "widened outer-trim mutant",
            _value_class_model(0x0B, allowed=frozenset({*trim_set, 0x0B})),
            "SAT",
        ),
        (
            "internal SP rejected by digit class",
            _value_class_model(0x20, allowed=digit_set),
            "UNSAT",
        ),
        (
            "internal-whitespace mutant",
            _value_class_model(0x20, allowed=frozenset({*digit_set, 0x20})),
            "SAT",
        ),
    )
    for label, formula, expected in controls:
        _expect(label, formula, expected)

    overflow_controls = (
        (
            "maximum exact final digit",
            _overflow_model(MAX_QUOTIENT, MAX_LAST_DIGIT),
            "SAT",
        ),
        (
            "one above maximum final digit",
            _overflow_model(MAX_QUOTIENT, MAX_LAST_DIGIT + 1),
            "UNSAT",
        ),
        ("maximum plus one accumulator", _overflow_model(MAX_QUOTIENT + 1, 0), "UNSAT"),
        (
            "missing multiply-add guard mutant",
            _overflow_model(MAX_QUOTIENT, MAX_LAST_DIGIT + 1, guard=False),
            "SAT",
        ),
        (
            "missing accumulator guard mutant",
            _overflow_model(MAX_QUOTIENT + 1, 0, guard=False),
            "SAT",
        ),
    )
    for label, formula, expected in overflow_controls:
        _expect(label, formula, expected)

    _expect(
        "30 final-step candidates satisfy arithmetic/guard equivalence",
        _overflow_equivalence_model(require_mismatch=False),
        "SAT",
    )
    _expect(
        "no guard/math mismatch over final-step candidate domain",
        _overflow_equivalence_model(require_mismatch=True),
        "UNSAT",
    )

    print(
        f"Committed HWEB38 public API replay passed {api_checks} checks; "
        "all 256 octets were exercised in single, outer, and interior positions."
    )
    print(
        "Bounded SAT passed 9 byte-class controls, 5 boundary controls, and "
        "an exhaustive 30-pair arithmetic/guard equivalence miter."
    )
    print(
        "Scope: SAT covers individual octets and final accumulator-step "
        "candidates. Long and leading-zero behavior is finite execution "
        "evidence, not a proof of arbitrary-length source execution."
    )


if __name__ == "__main__":
    run()
