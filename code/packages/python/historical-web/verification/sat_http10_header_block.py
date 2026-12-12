"""Bounded header-block grammar and source-linked HWEB30 API replay.

The SAT model composes abstract complete HWEB29 field lines. BLANK represents
the exact terminal empty CRLF line and BAD a rejected field line. The model
does not encode field bytes, an HTTP message start line, or body framing.
"""

from __future__ import annotations

import hashlib
import importlib
import os
import subprocess
import sys
from pathlib import Path

PACKAGE_SOURCE = Path(__file__).resolve().parents[1] / "src"
sys.path.insert(0, str(PACKAGE_SOURCE))

EVENTS = ("FIELD", "BLANK", "BAD", "EOF")
STATES = ("COLLECT", "CLOSED", "DONE")
SYMBOLIC_SLOTS = 5  # up to four line atoms followed by EOF
SOURCE_SHA256 = {
    "http10_header_block.py": (
        "2b9fa8b7c09bf59074db2d6d4e20663be3037e4698b2dc8586ff11b4fbd9fe0b"
    ),
    "http10_header_field_line.py": (
        "248db03e16e5e7f8706041b8fb53c222bfc81882318b1bf698446f3210aa3909"
    ),
    "http10_status_line.py": (
        "d9a408ccee318cae9d12b7dfbc1f3962cfc3f727ce3db18d3d772fa1875d094a"
    ),
}


class CNF:
    """Small one-hot transition-model encoder for the repository Go solver."""

    def __init__(self) -> None:
        self.next_variable = 1
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        result = self.next_variable
        self.next_variable += 1
        return result

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def exactly_one(self, literals: tuple[int, ...]) -> None:
        self.clause(*literals)
        for index, left in enumerate(literals):
            for right in literals[index + 1 :]:
                self.clause(-left, -right)

    def dimacs(self) -> str:
        lines = [f"p cnf {self.next_variable - 1} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _transition_table(mutant: str | None) -> dict[tuple[str, str], str]:
    transitions = {
        ("COLLECT", "FIELD"): "COLLECT",
        ("COLLECT", "BLANK"): "CLOSED",
        ("CLOSED", "EOF"): "DONE",
    }
    if mutant == "allow-incomplete":
        transitions[("COLLECT", "EOF")] = "DONE"
    elif mutant == "allow-post-terminator":
        transitions[("CLOSED", "FIELD")] = "CLOSED"
    elif mutant == "allow-second-blank":
        transitions[("CLOSED", "BLANK")] = "CLOSED"
    elif mutant == "allow-bad-field":
        transitions[("COLLECT", "BAD")] = "COLLECT"
    elif mutant is not None:
        raise ValueError(f"unknown mutant: {mutant}")
    return transitions


def _model(
    *,
    trace: tuple[str, ...] | None = None,
    require: tuple[str, ...] = (),
    require_two: tuple[str, ...] = (),
    forbid: tuple[str, ...] = (),
    require_field_after_terminator: bool = False,
    mutant: str | None = None,
) -> CNF:
    if trace is not None and (not trace or trace[-1] != "EOF"):
        raise ValueError("fixed trace must end in EOF")
    slots = len(trace) if trace is not None else SYMBOLIC_SLOTS
    formula = CNF()
    events = [{event: formula.var() for event in EVENTS} for _ in range(slots)]
    states = [{state: formula.var() for state in STATES} for _ in range(slots + 1)]
    for row in events:
        formula.exactly_one(tuple(row.values()))
    for row in states:
        formula.exactly_one(tuple(row.values()))
    formula.clause(states[0]["COLLECT"])

    if trace is not None:
        for index, event in enumerate(trace):
            formula.clause(events[index][event])
    else:
        formula.clause(events[-1]["EOF"])
        for row in events[:-1]:
            formula.clause(-row["EOF"])
    for event in require:
        formula.clause(*(row[event] for row in events))
    for event in require_two:
        matching = tuple(row[event] for row in events)
        pairs: list[int] = []
        for left_index, left in enumerate(matching):
            for right in matching[left_index + 1 :]:
                both = formula.var()
                formula.clause(-both, left)
                formula.clause(-both, right)
                formula.clause(both, -left, -right)
                pairs.append(both)
        formula.clause(*pairs)
    if require_field_after_terminator:
        witnesses: list[int] = []
        for index, row in enumerate(events):
            witness = formula.var()
            witnesses.append(witness)
            formula.clause(-witness, states[index]["CLOSED"])
            formula.clause(-witness, row["FIELD"])
            formula.clause(witness, -states[index]["CLOSED"], -row["FIELD"])
        formula.clause(*witnesses)
    for event in forbid:
        for row in events:
            formula.clause(-row[event])

    transitions = _transition_table(mutant)
    for index in range(slots):
        for state in STATES:
            for event in EVENTS:
                following = transitions.get((state, event))
                if following is None:
                    formula.clause(-states[index][state], -events[index][event])
                else:
                    formula.clause(
                        -states[index][state],
                        -events[index][event],
                        states[index + 1][following],
                    )
    formula.clause(states[-1]["DONE"])
    return formula


def _solve(formula: CNF) -> str:
    bridge = Path(__file__).with_name("go_sat")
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


def _check(label: str, actual: str, expected: str) -> None:
    if actual != expected:
        raise RuntimeError(f"{label}: solver returned {actual}, expected {expected}")


def _source_replay() -> int:
    package = Path(__file__).resolve().parents[1]
    source_dir = package / "src/historical_web"
    for filename, expected in SOURCE_SHA256.items():
        actual = hashlib.sha256((source_dir / filename).read_bytes()).hexdigest()
        if actual != expected or expected == "SOURCE_SHA256_PENDING":
            raise RuntimeError(
                f"source SHA mismatch for {filename}: expected {expected}, got {actual}"
            )

    public = importlib.import_module("historical_web")
    block_module = importlib.import_module("historical_web.http10_header_block")
    field_module = importlib.import_module("historical_web.http10_header_field_line")
    parse = public.parse_http10_header_block
    field_parse = public.parse_http10_header_field_line
    if parse is not block_module.parse_http10_header_block:
        raise RuntimeError("public block parser alias differs from pinned module API")
    if field_parse is not field_module.parse_http10_header_field_line:
        raise RuntimeError("public field parser alias differs from pinned module API")

    cases: tuple[tuple[bytes, tuple[object, ...]], ...] = (
        (b"\r\n", ()),
        (b"X: one\r\n\r\n", (field_parse(b"X: one\r\n"),)),
        (
            b"X: one\r\nx:two\r\nX:three\r\n\r\n",
            (
                field_parse(b"X: one\r\n"),
                field_parse(b"x:two\r\n"),
                field_parse(b"X:three\r\n"),
            ),
        ),
        (
            b"Bin:\x80\xff\t\r\n\r\n",
            (field_parse(b"Bin:\x80\xff\t\r\n"),),
        ),
    )
    checks = 0
    for wire, expected in cases:
        result = parse(wire)
        if type(result) is not tuple or result != expected:
            raise RuntimeError(f"block fields/order differ for {wire!r}: {result!r}")
        checks += 1

    invalid = (
        b"",
        b"X: incomplete",
        b"X: one\r\n",
        b"X: one\r\n\r\nbody",
        b"X: one\r\n\r\nY: two\r\n\r\n",
        b"X: one\r\n\r\n\r\n",
        b" \r\n\r\n",
        b"X: one\r\n folded\r\n\r\n",
    )
    for wire in invalid:
        try:
            parse(wire)
        except ValueError:
            checks += 1
            continue
        raise RuntimeError(f"invalid block was accepted: {wire!r}")

    try:
        parse("X: one\r\n\r\n")
    except TypeError:
        checks += 1
    else:
        raise RuntimeError("non-bytes block input did not raise TypeError")
    return checks


def run() -> None:
    fixed = (
        ("empty block", ("BLANK", "EOF"), None, "SAT"),
        ("one field block", ("FIELD", "BLANK", "EOF"), None, "SAT"),
        ("ordered duplicate fields", ("FIELD", "FIELD", "BLANK", "EOF"), None, "SAT"),
        ("missing terminal blank", ("EOF",), None, "UNSAT"),
        ("field without final blank", ("FIELD", "EOF"), None, "UNSAT"),
        ("post-terminator field", ("BLANK", "FIELD", "EOF"), None, "UNSAT"),
        (
            "post-terminator mutant witness",
            ("BLANK", "FIELD", "EOF"),
            "allow-post-terminator",
            "SAT",
        ),
        ("second blank line", ("BLANK", "BLANK", "EOF"), None, "UNSAT"),
        (
            "second blank mutant witness",
            ("BLANK", "BLANK", "EOF"),
            "allow-second-blank",
            "SAT",
        ),
        ("malformed field atom", ("BAD", "BLANK", "EOF"), None, "UNSAT"),
        (
            "malformed field mutant witness",
            ("BAD", "BLANK", "EOF"),
            "allow-bad-field",
            "SAT",
        ),
    )
    for label, trace, mutant, expected in fixed:
        _check(label, _solve(_model(trace=trace, mutant=mutant)), expected)

    symbolic = (
        ("bounded accepted sequence", (), (), (), False, None, "SAT"),
        (
            "bounded sequence requires terminator",
            (),
            ("BLANK",),
            (),
            False,
            None,
            "SAT",
        ),
        (
            "bounded sequence with no terminator",
            ("BLANK",),
            (),
            (),
            False,
            None,
            "UNSAT",
        ),
        (
            "missing-terminator symbolic mutant",
            ("BLANK",),
            (),
            (),
            False,
            "allow-incomplete",
            "SAT",
        ),
        (
            "two terminal blanks impossible",
            (),
            (),
            ("BLANK",),
            False,
            None,
            "UNSAT",
        ),
        (
            "duplicate-blank symbolic mutant",
            (),
            (),
            ("BLANK",),
            False,
            "allow-second-blank",
            "SAT",
        ),
        (
            "no field after symbolic terminator",
            (),
            (),
            (),
            True,
            None,
            "UNSAT",
        ),
        (
            "post-terminator field symbolic mutant",
            (),
            (),
            (),
            True,
            "allow-post-terminator",
            "SAT",
        ),
        (
            "no malformed field in symbolic accepted run",
            (),
            ("BAD",),
            (),
            False,
            None,
            "UNSAT",
        ),
        (
            "malformed field symbolic mutant",
            (),
            ("BAD",),
            (),
            False,
            "allow-bad-field",
            "SAT",
        ),
    )
    for (
        label,
        forbid,
        require,
        require_two,
        require_after,
        mutant,
        expected,
    ) in symbolic:
        _check(
            label,
            _solve(
                _model(
                    forbid=forbid,
                    require=require,
                    require_two=require_two,
                    require_field_after_terminator=require_after,
                    mutant=mutant,
                )
            ),
            expected,
        )

    checks = _source_replay()
    print(
        "HWEB30 bounded structural model passed 11 fixed traces and 10 symbolic "
        "queries over up to four abstract line atoms; weakened controls were SAT."
    )
    print(
        f"Pinned HWEB30/HWEB29 public API replay passed {checks} checks for "
        "empty, ordered/duplicate, opaque-byte, invalid-boundary, and type cases."
    )


if __name__ == "__main__":
    run()
