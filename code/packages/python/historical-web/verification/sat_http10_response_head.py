"""Bounded structural proof and source-pinned HWEB31 composition replay.

The model composes a valid HWEB23 status-line atom, a complete HWEB30 header
block atom, and EOF. It does not re-encode either earlier grammar.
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

EVENTS = ("STATUS", "BLOCK", "BAD_STATUS", "BAD_BLOCK", "SUFFIX", "EOF")
STATES = ("BEFORE_STATUS", "AFTER_STATUS", "AFTER_BLOCK", "DONE")
SOURCE_SHA256 = {
    "http10_response_head.py": (
        "fd016d27aa059b4432e1ed26539dabd7e5e63b0e61cb0150f6012421f2008688"
    ),
    "http10_status_line.py": (
        "d9a408ccee318cae9d12b7dfbc1f3962cfc3f727ce3db18d3d772fa1875d094a"
    ),
    "http10_header_block.py": (
        "2b9fa8b7c09bf59074db2d6d4e20663be3037e4698b2dc8586ff11b4fbd9fe0b"
    ),
    "http10_header_field_line.py": (
        "248db03e16e5e7f8706041b8fb53c222bfc81882318b1bf698446f3210aa3909"
    ),
}


class CNF:
    """Small one-hot state/event encoder for the Go CDCL bridge."""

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
        ("BEFORE_STATUS", "STATUS"): "AFTER_STATUS",
        ("AFTER_STATUS", "BLOCK"): "AFTER_BLOCK",
        ("AFTER_BLOCK", "EOF"): "DONE",
    }
    if mutant == "allow-missing-status":
        transitions[("BEFORE_STATUS", "BLOCK")] = "AFTER_BLOCK"
    elif mutant == "allow-missing-block":
        transitions[("AFTER_STATUS", "EOF")] = "DONE"
    elif mutant == "allow-malformed-status":
        transitions[("BEFORE_STATUS", "BAD_STATUS")] = "AFTER_STATUS"
    elif mutant == "allow-malformed-block":
        transitions[("AFTER_STATUS", "BAD_BLOCK")] = "AFTER_BLOCK"
    elif mutant == "allow-second-status":
        transitions[("AFTER_STATUS", "STATUS")] = "AFTER_STATUS"
    elif mutant == "allow-suffix":
        transitions[("AFTER_BLOCK", "SUFFIX")] = "AFTER_BLOCK"
    elif mutant is not None:
        raise ValueError(f"unknown mutant: {mutant}")
    return transitions


def _model(
    *,
    slots: int = 3,
    trace: tuple[str, ...] | None = None,
    require: tuple[str, ...] = (),
    require_two: tuple[str, ...] = (),
    forbid: tuple[str, ...] = (),
    mutant: str | None = None,
) -> CNF:
    if trace is not None:
        slots = len(trace)
        if not trace or trace[-1] != "EOF":
            raise ValueError("fixed trace must end in EOF")
    if slots < 2:
        raise ValueError("the sequence must include a content slot and EOF")

    formula = CNF()
    events = [{event: formula.var() for event in EVENTS} for _ in range(slots)]
    states = [{state: formula.var() for state in STATES} for _ in range(slots + 1)]
    for row in events:
        formula.exactly_one(tuple(row.values()))
    for row in states:
        formula.exactly_one(tuple(row.values()))
    formula.clause(states[0]["BEFORE_STATUS"])

    if trace is not None:
        for index, event in enumerate(trace):
            formula.clause(events[index][event])
    else:
        formula.clause(events[-1]["EOF"])
        for row in events[:-1]:
            formula.clause(-row["EOF"])
    for event in require:
        formula.clause(*(row[event] for row in events))
    for event in forbid:
        for row in events:
            formula.clause(-row[event])
    for event in require_two:
        matching = tuple(row[event] for row in events)
        witnesses: list[int] = []
        for left_index, left in enumerate(matching):
            for right in matching[left_index + 1 :]:
                both = formula.var()
                formula.clause(-both, left)
                formula.clause(-both, right)
                formula.clause(both, -left, -right)
                witnesses.append(both)
        formula.clause(*witnesses)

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
    modules = {
        "http10_response_head": importlib.import_module(
            "historical_web.http10_response_head"
        ),
        "http10_status_line": importlib.import_module(
            "historical_web.http10_status_line"
        ),
        "http10_header_block": importlib.import_module(
            "historical_web.http10_header_block"
        ),
        "http10_header_field_line": importlib.import_module(
            "historical_web.http10_header_field_line"
        ),
    }
    aliases = (
        ("parse_http10_response_head", "http10_response_head"),
        ("parse_http10_status_line", "http10_status_line"),
        ("parse_http10_header_block", "http10_header_block"),
        ("parse_http10_header_field_line", "http10_header_field_line"),
    )
    for public_name, module_name in aliases:
        if getattr(public, public_name) is not getattr(
            modules[module_name], public_name
        ):
            raise RuntimeError(f"public alias {public_name} differs from pinned module")

    parse_head = public.parse_http10_response_head
    parse_status = public.parse_http10_status_line
    parse_block = public.parse_http10_header_block
    response_type = modules["http10_response_head"].Http10ResponseHead
    status_type = modules["http10_status_line"].Http10StatusLine
    field_type = modules["http10_header_field_line"].Http10HeaderFieldLine
    if public.Http10StatusLine is not status_type:
        raise RuntimeError("public status value alias differs from pinned module")
    if public.Http10HeaderFieldLine is not field_type:
        raise RuntimeError("public field value alias differs from pinned module")
    if public.Http10ResponseHead is not response_type:
        raise RuntimeError(
            "public response-head value alias differs from pinned module"
        )

    cases = (
        (
            b"HTTP/1.0 200 OK\r\n\r\n",
            b"HTTP/1.0 200 OK\r\n",
            b"\r\n",
        ),
        (
            b"HTTP/1.0 199 \x80reason\r\nX: one\r\n\r\n",
            b"HTTP/1.0 199 \x80reason\r\n",
            b"X: one\r\n\r\n",
        ),
        (
            b"HTTP/1.0 503  Unavailable\r\nX: one\r\nx:two\r\nX:three\r\n\r\n",
            b"HTTP/1.0 503  Unavailable\r\n",
            b"X: one\r\nx:two\r\nX:three\r\n\r\n",
        ),
    )
    checks = 0
    for wire, status_wire, block_wire in cases:
        result = parse_head(wire)
        if type(result) is not response_type:
            raise RuntimeError("response head has the wrong exact result type")
        expected_status = parse_status(status_wire)
        expected_headers = parse_block(block_wire)
        if type(result.status_line) is not status_type:
            raise RuntimeError("response status has the wrong exact record type")
        if result.status_line != expected_status or result.headers != expected_headers:
            raise RuntimeError(f"composed result differs for {wire!r}")
        if type(result.headers) is not tuple or any(
            type(field) is not field_type for field in result.headers
        ):
            raise RuntimeError("response headers are not exact ordered field records")
        checks += 1

    invalid = (
        b"HTTP/1.0 200 OK\r\n",
        b"HTTP/1.0 200 OK\n\r\n",
        b"HTTP/1.0 099 Nope\r\n\r\n",
        b"HTTP/1.0 200\r\n\r\n",
        b"HTTP/1.0 200 OK\r\nX: one\r\n",
        b"HTTP/1.0 200 OK\r\nX: one\r\n\r\nbody",
        b"HTTP/1.0 200 OK\r\n\r\n\r\n",
        b"HTTP/1.0 200 OK\r\nX: one\r\n folded\r\n\r\n",
    )
    for wire in invalid:
        try:
            parse_head(wire)
        except ValueError:
            checks += 1
            continue
        raise RuntimeError(f"invalid response head was accepted: {wire!r}")
    for invalid_wire in (
        "HTTP/1.0 200 OK\r\n\r\n",
        bytearray(b"HTTP/1.0 200 OK\r\n\r\n"),
    ):
        try:
            parse_head(invalid_wire)
        except TypeError:
            checks += 1
            continue
        raise RuntimeError(
            "non-exact bytes response-head input did not raise TypeError"
        )
    return checks


def run() -> None:
    fixed = (
        ("complete empty-header response", ("STATUS", "BLOCK", "EOF"), None, "SAT"),
        ("missing status", ("BLOCK", "EOF"), None, "UNSAT"),
        ("missing header block", ("STATUS", "EOF"), None, "UNSAT"),
        ("malformed status", ("BAD_STATUS", "BLOCK", "EOF"), None, "UNSAT"),
        (
            "malformed status mutant",
            ("BAD_STATUS", "BLOCK", "EOF"),
            "allow-malformed-status",
            "SAT",
        ),
        ("malformed block", ("STATUS", "BAD_BLOCK", "EOF"), None, "UNSAT"),
        (
            "malformed block mutant",
            ("STATUS", "BAD_BLOCK", "EOF"),
            "allow-malformed-block",
            "SAT",
        ),
        ("reversed composition", ("BLOCK", "STATUS", "EOF"), None, "UNSAT"),
        (
            "two status lines",
            ("STATUS", "STATUS", "BLOCK", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "second status mutant",
            ("STATUS", "STATUS", "BLOCK", "EOF"),
            "allow-second-status",
            "SAT",
        ),
        ("suffix after block", ("STATUS", "BLOCK", "SUFFIX", "EOF"), None, "UNSAT"),
        (
            "suffix mutant",
            ("STATUS", "BLOCK", "SUFFIX", "EOF"),
            "allow-suffix",
            "SAT",
        ),
    )
    for label, trace, mutant, expected in fixed:
        _check(label, _solve(_model(trace=trace, mutant=mutant)), expected)

    symbolic = (
        ("symbolic exact composition", 3, (), (), None, "SAT"),
        ("missing status impossible", 2, (), ("STATUS",), None, "UNSAT"),
        (
            "missing status mutant witness",
            2,
            (),
            ("STATUS",),
            "allow-missing-status",
            "SAT",
        ),
        ("missing block impossible", 2, (), ("BLOCK",), None, "UNSAT"),
        (
            "missing block mutant witness",
            2,
            (),
            ("BLOCK",),
            "allow-missing-block",
            "SAT",
        ),
        ("malformed status impossible", 3, ("BAD_STATUS",), (), None, "UNSAT"),
        (
            "malformed status mutant witness",
            3,
            ("BAD_STATUS",),
            (),
            "allow-malformed-status",
            "SAT",
        ),
        ("malformed block impossible", 3, ("BAD_BLOCK",), (), None, "UNSAT"),
        (
            "malformed block mutant witness",
            3,
            ("BAD_BLOCK",),
            (),
            "allow-malformed-block",
            "SAT",
        ),
    )
    for label, slots, require, forbid, mutant, expected in symbolic:
        _check(
            label,
            _solve(_model(slots=slots, require=require, forbid=forbid, mutant=mutant)),
            expected,
        )

    _check(
        "symbolic second status impossible",
        _solve(_model(slots=4, require_two=("STATUS",))),
        "UNSAT",
    )
    _check(
        "symbolic second status mutant witness",
        _solve(_model(slots=4, require_two=("STATUS",), mutant="allow-second-status")),
        "SAT",
    )
    _check(
        "symbolic suffix impossible",
        _solve(_model(slots=4, require=("SUFFIX",))),
        "UNSAT",
    )
    _check(
        "symbolic suffix mutant witness",
        _solve(_model(slots=4, require=("SUFFIX",), mutant="allow-suffix")),
        "SAT",
    )

    checks = _source_replay()
    print(
        "HWEB31 structural composition passed 12 fixed traces and 13 symbolic "
        "queries; weakened order, missing-part, duplicate-status, and suffix "
        "controls were SAT."
    )
    print(
        f"Pinned response/status/block public API replay passed {checks} checks, "
        "including exact result types, first-CRLF slicing, ordering, duplicates, "
        "raw bytes, malformed boundaries, suffixes, and exact input types."
    )


if __name__ == "__main__":
    run()
