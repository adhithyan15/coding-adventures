"""Source-pinned HWEB42 replay and bounded reference/overflow SAT.

SAT covers ASCII digit/follower classes, the full byte accumulator × digit
relation, and a one-pass output-stage abstraction. Public API replay checks
selected RFC 1866 boundaries, delimiter seams, long runs, and no-rescan output.
"""

from __future__ import annotations

import hashlib
import importlib
import json
import os
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
SOURCE = PACKAGE / "src/historical_web/html2_decimal_references_1995.py"
SOURCE_RELATIVE = (
    "code/packages/python/historical-web/src/historical_web/"
    "html2_decimal_references_1995.py"
)
SOURCE_SHA256 = "99387b56984242fc675d7daef9508bced3dd9404b884fa0c22d482bb4e5c3f6e"
FIXTURE = (
    REPO / "code/specs/fixtures/historical-web-html2-decimal-references-v1/vectors.json"
)
FIXTURE_SHA256 = "232fe8887218208b07242816e3de46d6c13a489a04884f5496cfce59a66d7f41"
MAX_POSITION = 255
FOLLOWERS = frozenset(
    ord(character)
    for character in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.-"
)
ASCII_DIGITS = frozenset(range(ord("0"), ord("9") + 1))
ASSIGNED = frozenset({9, 10, 13, *range(32, 127), *range(160, 256)})
sys.path.insert(0, str(PACKAGE / "src"))

import historical_web  # noqa: E402


class CNF:
    """Minimal DIMACS builder for the repository's Go CDCL bridge."""

    def __init__(self) -> None:
        self.count = 0
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        self.count += 1
        return self.count

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def exactly_one(self, variables: tuple[int, ...]) -> None:
        self.clause(*variables)
        for index, left in enumerate(variables):
            for right in variables[index + 1 :]:
                self.clause(-left, -right)

    def dimacs(self) -> str:
        lines = [f"p cnf {self.count} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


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


def _constant(formula: CNF, value: bool) -> int:
    variable = formula.var()
    formula.clause(variable if value else -variable)
    return variable


def _and(formula: CNF, left: int, right: int) -> int:
    output = formula.var()
    formula.clause(-left, -right, output)
    formula.clause(left, -output)
    formula.clause(right, -output)
    return output


def _or(formula: CNF, left: int, right: int) -> int:
    output = formula.var()
    formula.clause(-left, output)
    formula.clause(-right, output)
    formula.clause(left, right, -output)
    return output


def _xor(formula: CNF, left: int, right: int) -> int:
    output = formula.var()
    formula.clause(left, right, -output)
    formula.clause(-left, -right, -output)
    formula.clause(-left, right, output)
    formula.clause(left, -right, output)
    return output


def _full_adder(formula: CNF, left: int, right: int, carry: int) -> tuple[int, int]:
    pair_xor = _xor(formula, left, right)
    result = _xor(formula, pair_xor, carry)
    left_right = _and(formula, left, right)
    left_carry = _and(formula, left, carry)
    right_carry = _and(formula, right, carry)
    next_carry = _or(formula, _or(formula, left_right, left_carry), right_carry)
    return result, next_carry


def _add_bits(
    formula: CNF, left: tuple[int, ...], right: tuple[int, ...]
) -> tuple[int, ...]:
    if len(left) != len(right):
        raise ValueError("binary adder inputs must have equal width")
    carry = _constant(formula, False)
    result = []
    for left_bit, right_bit in zip(left, right, strict=True):
        total, carry = _full_adder(formula, left_bit, right_bit, carry)
        result.append(total)
    return tuple(result)


def _le_constant(formula: CNF, bits: tuple[int, ...], maximum: int) -> int:
    predicate = formula.var()
    for value in range(1 << len(bits)):
        mismatch = tuple(
            -bit if value & (1 << index) else bit for index, bit in enumerate(bits)
        )
        formula.clause(*mismatch, predicate if value <= maximum else -predicate)
    return predicate


def _fix_bits(formula: CNF, bits: tuple[int, ...], value: int) -> None:
    for index, bit in enumerate(bits):
        formula.clause(bit if value & (1 << index) else -bit)


def _numeric_circuit(
    *, weakened_guard: bool = False
) -> tuple[CNF, tuple[int, ...], tuple[int, ...], int, int]:
    """Build 8-bit acc × 4-bit digit guard and exact 12-bit multiply-add fit."""
    formula = CNF()
    accumulator = tuple(formula.var() for _ in range(8))
    digit = tuple(formula.var() for _ in range(4))
    digit_valid = _le_constant(formula, digit, 9)
    formula.clause(digit_valid)

    acc_le_25 = _le_constant(formula, accumulator, 25)
    acc_le_24 = _le_constant(formula, accumulator, 24)
    digit_le_5 = _le_constant(formula, digit, 5)
    digit_le_6 = _le_constant(formula, digit, 6) if weakened_guard else digit_le_5
    low_guard = _and(formula, acc_le_25, digit_le_6)
    high_guard = _and(formula, acc_le_24, -digit_le_5)
    guard = _or(formula, low_guard, high_guard)

    zero = _constant(formula, False)
    times_two = (zero, *accumulator, zero, zero, zero)
    times_eight = (zero, zero, zero, *accumulator, zero)
    product = _add_bits(formula, tuple(times_two), tuple(times_eight))
    digit_extended = (*digit, *(zero for _ in range(8)))
    total = _add_bits(formula, product, tuple(digit_extended))
    overflow = _constant(formula, False)
    for bit in total[8:]:
        overflow = _or(formula, overflow, bit)
    fits = -overflow
    return formula, accumulator, digit, guard, fits


def _numeric_pair_model(
    accumulator: int,
    digit: int,
    *,
    weakened_guard: bool = False,
    require_guard_accept: bool = True,
    require_fit: bool | None = None,
) -> CNF:
    formula, accumulator_bits, digit_bits, guard, fits = _numeric_circuit(
        weakened_guard=weakened_guard
    )
    _fix_bits(formula, accumulator_bits, accumulator)
    _fix_bits(formula, digit_bits, digit)
    if require_guard_accept:
        formula.clause(guard)
    if require_fit is not None:
        formula.clause(fits if require_fit else -fits)
    return formula


def _numeric_equivalence_model(*, mismatch: bool) -> CNF:
    formula, _accumulator, _digit, guard, fits = _numeric_circuit()
    if mismatch:
        formula.clause(guard, fits)
        formula.clause(-guard, -fits)
    else:
        formula.clause(-guard, fits)
        formula.clause(guard, -fits)
    return formula


def _delimiter_model(
    *, tail_class: str, semicolon: bool, enforce_gate: bool = True
) -> CNF:
    """Model one tail class after the maximal ASCII digit run has ended.

    NAME is an ASCII letter, dot, or hyphen. A following digit belongs to the
    maximal digit run itself and is exercised separately as a run extension.
    """
    classes = ("NAME", "OTHER", "EOF")
    if tail_class not in classes:
        raise ValueError(f"unknown reference-tail class: {tail_class}")
    formula = CNF()
    tails = tuple(formula.var() for _ in classes)
    formula.exactly_one(tails)
    semi = formula.var()
    formula.clause(semi if semicolon else -semi)
    if enforce_gate:
        # A maximal digit run cannot be followed by an SGML name character
        # unless a semicolon explicitly ends the numeric reference.
        formula.clause(-tails[classes.index("NAME")], semi)
    formula.clause(tails[classes.index(tail_class)])
    return formula


def _retokenization_model(*, trace: tuple[str, ...], allow_rescan: bool = False) -> CNF:
    states = ("SCAN", "EMITTED_AMP", "DONE")
    events = ("AMP_REFERENCE", "COPY_SUFFIX", "RESCAN", "EOF")
    if not trace or trace[-1] != "EOF":
        raise ValueError("one-pass trace must end with EOF")
    relation = {
        ("SCAN", "AMP_REFERENCE"): "EMITTED_AMP",
        ("EMITTED_AMP", "COPY_SUFFIX"): "DONE",
        ("DONE", "EOF"): "DONE",
    }
    if allow_rescan:
        relation[("EMITTED_AMP", "COPY_SUFFIX")] = "SCAN"
        relation[("SCAN", "RESCAN")] = "DONE"

    formula = CNF()
    rows = [{event: formula.var() for event in events} for _ in trace]
    state_rows = [
        {state: formula.var() for state in states} for _ in range(len(trace) + 1)
    ]
    for row in rows:
        formula.exactly_one(tuple(row.values()))
    for row in state_rows:
        formula.exactly_one(tuple(row.values()))
    formula.clause(state_rows[0]["SCAN"])
    for index, event in enumerate(trace):
        if event not in events:
            raise ValueError(f"unknown output-stage event {event}")
        formula.clause(rows[index][event])
    for index in range(len(trace)):
        for state in states:
            for event in events:
                following = relation.get((state, event))
                if following is None:
                    formula.clause(-state_rows[index][state], -rows[index][event])
                else:
                    formula.clause(
                        -state_rows[index][state],
                        -rows[index][event],
                        state_rows[index + 1][following],
                    )
    formula.clause(state_rows[-1]["DONE"])
    return formula


def _solve(formula: CNF) -> str:
    result = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "."],
        cwd=PACKAGE / "verification/go_sat",
        input=formula.dimacs(),
        text=True,
        capture_output=True,
        check=False,
        timeout=90,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    if result.returncode != 0:
        raise RuntimeError(f"Go CDCL bridge failed:\n{result.stderr}")
    return result.stdout.strip().upper()


def _expect(label: str, formula: CNF, expected: str) -> None:
    actual = _solve(formula)
    if actual != expected:
        raise RuntimeError(f"{label}: solver returned {actual}, expected {expected}")


def _pin_source_and_alias() -> None:
    committed = subprocess.run(
        ["git", "show", f"HEAD:{SOURCE_RELATIVE}"],
        cwd=REPO,
        capture_output=True,
        check=True,
    ).stdout
    current = SOURCE.read_bytes()
    digest = hashlib.sha256(current).hexdigest()
    if current != committed or digest != SOURCE_SHA256:
        raise RuntimeError(f"HWEB42 semantic source pin mismatch: {digest}")
    fixture_bytes = FIXTURE.read_bytes()
    fixture_digest = hashlib.sha256(fixture_bytes).hexdigest()
    if fixture_digest != FIXTURE_SHA256:
        raise RuntimeError(f"HWEB42 fixture pin mismatch: {fixture_digest}")
    module = importlib.import_module("historical_web.html2_decimal_references_1995")
    if historical_web.decode_html2_decimal_references_1995 is not (
        module.decode_html2_decimal_references_1995
    ):
        raise RuntimeError("public HWEB42 alias differs from its semantic module")


def _value_error(label: str, source: str) -> None:
    try:
        historical_web.decode_html2_decimal_references_1995(source)
    except ValueError:
        return
    raise RuntimeError(f"{label}: expected ValueError for {source!r}")


def _api_replay() -> int:
    _pin_source_and_alias()
    decode = historical_web.decode_html2_decimal_references_1995
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    checks = 0
    assigned = (9, 10, 13, 32, 65, 126, 160, 255)
    for position in assigned:
        source = f"&#{position};"
        if decode(source) != chr(position):
            raise RuntimeError(f"assigned position {position} decoded incorrectly")
        checks += 1
    for position in (0, 8, 11, 12, 14, 31, 127, 128, 159, 256, 999):
        _value_error(f"unassigned/out-of-range position {position}", f"&#{position};")
        checks += 1

    valid = (
        ("&#65;", "A"),
        ("&#65", "A"),
        ("&#65;A", "AA"),
        ("&#65&", "A&"),
        ("&#65_", "A_"),
        ("&#65é", "Aé"),
        ("&#00065;", "A"),
        ("&#38;#60;", "&#60;"),
        ("<P>&#60;</P>", "<P><</P>"),
        ("x\r\n&#169;", "x\r\n©"),
        ("&#" + "0" * 20000 + "65;", "A"),
        ("&#" + "0" * 10000 + "255;", chr(255)),
        ("&#65;x", "Ax"),
    )
    for source, expected in valid:
        if decode(source) != expected:
            raise RuntimeError(f"valid reference result mismatch for {source[:48]!r}")
        checks += 1

    literal = (
        "&#",
        "&#x41;",
        "&#A;",
        "&#+65;",
        "&amp; &#not-a-number",
        "٠ &#١;",
    )
    for source in literal:
        if decode(source) != source:
            raise RuntimeError(f"unrecognized nondecimal form changed: {source!r}")
        checks += 1

    for source in ("&#65x", "&#65A", "&#65-", "&#65."):
        _value_error("ambiguous missing semicolon", source)
        checks += 1
    _value_error("maximal digit run exceeds position range", "&#651")
    checks += 1
    for source in ("&#" + "0" * 10000 + "256;", "&#" + "9" * 10000 + ";"):
        _value_error("long numeric overflow", source)
        checks += 1

    class StringSubclass(str):
        pass

    for wrong_type in fixture["type_errors"]:
        if type(wrong_type) is str:
            raise RuntimeError("fixture type_errors contains a valid built-in str")
        try:
            decode(wrong_type)  # type: ignore[arg-type]
        except TypeError:
            checks += 1
        else:
            raise RuntimeError(f"accepted fixture type-error value {wrong_type!r}")
    for wrong_type in (b"&#65;", StringSubclass("&#65;")):
        try:
            decode(wrong_type)  # type: ignore[arg-type]
        except TypeError:
            checks += 1
        else:
            raise RuntimeError(f"accepted non-exact str type {type(wrong_type)}")
    return checks


def run() -> None:
    replay = _api_replay()

    byte_queries = (
        ("ASCII digit accepted", _byte_model(ord("9"), ASCII_DIGITS), "SAT"),
        ("ASCII letter is not a digit", _byte_model(ord("A"), ASCII_DIGITS), "UNSAT"),
        (
            "digit mutant admits letter",
            _byte_model(ord("A"), frozenset({*ASCII_DIGITS, ord("A")})),
            "SAT",
        ),
        ("SGML name follower A", _byte_model(ord("A"), FOLLOWERS), "SAT"),
        ("SGML name follower dot", _byte_model(ord("."), FOLLOWERS), "SAT"),
        (
            "underscore is not SGML name follower",
            _byte_model(ord("_"), FOLLOWERS),
            "UNSAT",
        ),
        ("semicolon is not name follower", _byte_model(ord(";"), FOLLOWERS), "UNSAT"),
    )
    for label, formula, expected in byte_queries:
        _expect(label, formula, expected)

    delimiter_queries = (
        (
            "missing semicolon before name rejected",
            _delimiter_model(tail_class="NAME", semicolon=False),
            "UNSAT",
        ),
        (
            "missing-semicolon gate mutant",
            _delimiter_model(tail_class="NAME", semicolon=False, enforce_gate=False),
            "SAT",
        ),
        (
            "semicolon resolves name ambiguity",
            _delimiter_model(tail_class="NAME", semicolon=True),
            "SAT",
        ),
        (
            "missing semicolon before other allowed",
            _delimiter_model(tail_class="OTHER", semicolon=False),
            "SAT",
        ),
        (
            "missing semicolon at EOF allowed",
            _delimiter_model(tail_class="EOF", semicolon=False),
            "SAT",
        ),
    )
    for label, formula, expected in delimiter_queries:
        _expect(label, formula, expected)

    position_queries = (
        ("position 9 assigned", _byte_model(9, ASSIGNED), "SAT"),
        ("position 13 assigned", _byte_model(13, ASSIGNED), "SAT"),
        ("position 160 assigned", _byte_model(160, ASSIGNED), "SAT"),
        ("position 255 assigned", _byte_model(255, ASSIGNED), "SAT"),
        ("position 11 unused", _byte_model(11, ASSIGNED), "UNSAT"),
        ("position 127 unused", _byte_model(127, ASSIGNED), "UNSAT"),
        (
            "assigned-position mutant admits DEL",
            _byte_model(127, frozenset({*ASSIGNED, 127})),
            "SAT",
        ),
    )
    for label, formula, expected in position_queries:
        _expect(label, formula, expected)

    numeric_queries = (
        ("assigned maximum position is accepted", _numeric_pair_model(25, 5), "SAT"),
        ("pre-update guard rejects 256", _numeric_pair_model(25, 6), "UNSAT"),
        ("pre-update guard rejects 260", _numeric_pair_model(26, 0), "UNSAT"),
        (
            "weakened guard admits 256 witness",
            _numeric_pair_model(25, 6, weakened_guard=True, require_fit=False),
            "SAT",
        ),
        (
            "exact 8-bit/4-bit guard-fit relation",
            _numeric_equivalence_model(mismatch=False),
            "SAT",
        ),
        (
            "no guard-fit mismatch across 2,560 pairs",
            _numeric_equivalence_model(mismatch=True),
            "UNSAT",
        ),
    )
    for label, formula, expected in numeric_queries:
        _expect(label, formula, expected)

    _expect(
        "one pass emits reference ampersand then copies suffix",
        _retokenization_model(trace=("AMP_REFERENCE", "COPY_SUFFIX", "EOF")),
        "SAT",
    )
    _expect(
        "one-pass model forbids rescanning emitted output",
        _retokenization_model(trace=("AMP_REFERENCE", "COPY_SUFFIX", "RESCAN", "EOF")),
        "UNSAT",
    )
    _expect(
        "recursive-rescan mutant witness",
        _retokenization_model(
            trace=("AMP_REFERENCE", "COPY_SUFFIX", "RESCAN", "EOF"),
            allow_rescan=True,
        ),
        "SAT",
    )

    print(
        f"Pinned HWEB42 public API replay passed {replay} focused checks for "
        "assigned positions, delimiter seams, types, long values, and one-pass output."
    )
    print(
        "Bounded SAT passed 7 octet-class, 5 delimiter, 7 assigned-position, "
        "6 numeric, and 3 "
        "one-pass/output-stage queries. Numeric equivalence covers all 2,560 "
        "8-bit accumulator × 4-bit decimal digit pairs."
    )
    print(
        "Scope: source replay is finite; SAT models single-byte classes, the "
        "complete bounded numeric step, and an abstract no-rescan stage."
    )


if __name__ == "__main__":
    run()
