"""Bounded independent SAT model for the HWEB26 list transition profile.

The event model checks the finite structural grammar from HWEB26. It omits
character scanning, text values, entities, and the Python parser's control
flow; exact-source replay is separate evidence.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

EVENTS = ("WS", "TEXT", "UL", "OL", "LI", "/LI", "/UL", "/OL", "EOF")
STATES = (
    "OUTSIDE",
    "UL_EMPTY",
    "UL_ITEM",
    "UL_AFTER_ITEM",
    "UL_CLOSED",
    "OL_EMPTY",
    "OL_ITEM",
    "OL_AFTER_ITEM",
    "OL_CLOSED",
    "DONE_UL",
    "DONE_OL",
)
SLOTS = 7
EXPECTED_RUNTIME_SHA256 = (
    "418c7694e427fbd78a0681ef7e0ec7ff81d5ea2fdf2c527c5d873befe43738e9"
)


class CNF:
    """Small one-hot Tseitin encoder using signed DIMACS literals."""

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


def _transitions() -> dict[tuple[str, str], str]:
    """Independent HWEB26 abstract grammar transition table."""
    table: dict[tuple[str, str], str] = {
        ("OUTSIDE", "WS"): "OUTSIDE",
        ("OUTSIDE", "UL"): "UL_EMPTY",
        ("OUTSIDE", "OL"): "OL_EMPTY",
        ("UL_EMPTY", "WS"): "UL_EMPTY",
        ("UL_EMPTY", "LI"): "UL_ITEM",
        ("OL_EMPTY", "WS"): "OL_EMPTY",
        ("OL_EMPTY", "LI"): "OL_ITEM",
        ("UL_ITEM", "TEXT"): "UL_ITEM",
        ("UL_ITEM", "WS"): "UL_ITEM",
        ("UL_ITEM", "LI"): "UL_ITEM",
        ("UL_ITEM", "/LI"): "UL_AFTER_ITEM",
        ("UL_ITEM", "/UL"): "UL_CLOSED",
        ("UL_AFTER_ITEM", "WS"): "UL_AFTER_ITEM",
        ("UL_AFTER_ITEM", "LI"): "UL_ITEM",
        ("UL_AFTER_ITEM", "/UL"): "UL_CLOSED",
        ("OL_ITEM", "TEXT"): "OL_ITEM",
        ("OL_ITEM", "WS"): "OL_ITEM",
        ("OL_ITEM", "LI"): "OL_ITEM",
        ("OL_ITEM", "/LI"): "OL_AFTER_ITEM",
        ("OL_ITEM", "/OL"): "OL_CLOSED",
        ("OL_AFTER_ITEM", "WS"): "OL_AFTER_ITEM",
        ("OL_AFTER_ITEM", "LI"): "OL_ITEM",
        ("OL_AFTER_ITEM", "/OL"): "OL_CLOSED",
        ("UL_CLOSED", "WS"): "UL_CLOSED",
        ("UL_CLOSED", "EOF"): "DONE_UL",
        ("OL_CLOSED", "WS"): "OL_CLOSED",
        ("OL_CLOSED", "EOF"): "DONE_OL",
    }
    return table


def _model(
    trace: tuple[str, ...] | None = None,
    *,
    mutant: str | None = None,
    require_events: tuple[str, ...] = (),
    forbid_events: tuple[str, ...] = (),
    require_two_root_starts: bool = False,
) -> CNF:
    if trace is not None and (len(trace) > SLOTS or not trace or trace[-1] != "EOF"):
        raise ValueError("trace must fit the fixed slots and end in EOF")
    slots = len(trace) if trace is not None else SLOTS
    formula = CNF()
    event_rows = [{event: formula.var() for event in EVENTS} for _ in range(slots)]
    state_rows = [{state: formula.var() for state in STATES} for _ in range(slots + 1)]
    for row in event_rows:
        formula.exactly_one(tuple(row.values()))
    for row in state_rows:
        formula.exactly_one(tuple(row.values()))

    formula.clause(state_rows[0]["OUTSIDE"])
    if trace is not None:
        for slot, event in enumerate(trace):
            formula.clause(event_rows[slot][event])
    for event in require_events:
        formula.clause(*(row[event] for row in event_rows))
    for event in forbid_events:
        for row in event_rows:
            formula.clause(-row[event])
    if require_two_root_starts:
        root_start_events = [row[event] for row in event_rows for event in ("UL", "OL")]
        for skipped in range(len(root_start_events)):
            formula.clause(
                *(
                    literal
                    for index, literal in enumerate(root_start_events)
                    if index != skipped
                )
            )

    transitions = _transitions()
    if mutant == "allow-empty-root":
        transitions[("UL_EMPTY", "/UL")] = "UL_CLOSED"
        transitions[("OL_EMPTY", "/OL")] = "OL_CLOSED"
    elif mutant == "allow-mismatched-root-end":
        transitions[("UL_ITEM", "/OL")] = "UL_CLOSED"
        transitions[("UL_AFTER_ITEM", "/OL")] = "UL_CLOSED"
        transitions[("OL_ITEM", "/UL")] = "OL_CLOSED"
        transitions[("OL_AFTER_ITEM", "/UL")] = "OL_CLOSED"
    elif mutant == "allow-eof-with-open-root":
        transitions[("UL_ITEM", "EOF")] = "DONE_UL"
        transitions[("UL_AFTER_ITEM", "EOF")] = "DONE_UL"
        transitions[("OL_ITEM", "EOF")] = "DONE_OL"
        transitions[("OL_AFTER_ITEM", "EOF")] = "DONE_OL"
    elif mutant == "allow-orphan-li-end":
        transitions[("OUTSIDE", "/LI")] = "OUTSIDE"
        transitions[("UL_EMPTY", "/LI")] = "UL_EMPTY"
        transitions[("OL_EMPTY", "/LI")] = "OL_EMPTY"
    elif mutant == "allow-second-root":
        transitions[("UL_CLOSED", "UL")] = "UL_EMPTY"
        transitions[("OL_CLOSED", "OL")] = "OL_EMPTY"
    else:
        if mutant is not None:
            raise ValueError(f"unknown mutation: {mutant}")

    for slot in range(slots):
        for state in STATES:
            for event in EVENTS:
                next_state = transitions.get((state, event))
                if next_state is None:
                    formula.clause(-state_rows[slot][state], -event_rows[slot][event])
                else:
                    formula.clause(
                        -state_rows[slot][state],
                        -event_rows[slot][event],
                        state_rows[slot + 1][next_state],
                    )
    formula.clause(state_rows[slots]["DONE_UL"], state_rows[slots]["DONE_OL"])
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


def _replay_public_api() -> int:
    package_root = Path(__file__).resolve().parents[1]
    runtime_source = package_root / "src/historical_web/html2_lists_1995.py"
    actual_sha256 = hashlib.sha256(runtime_source.read_bytes()).hexdigest()
    if actual_sha256 != EXPECTED_RUNTIME_SHA256:
        raise RuntimeError(
            "HWEB26 replay source SHA-256 mismatch: expected "
            f"{EXPECTED_RUNTIME_SHA256}, got {actual_sha256}"
        )
    sys.path.insert(0, str(package_root / "src"))
    from historical_web import Element, parse_html2_lists_1995

    tag_source = {
        "UL": "<UL>",
        "OL": "<OL>",
        "LI": "<LI>",
        "/LI": "</LI>",
        "/UL": "</UL>",
        "/OL": "</OL>",
        "TEXT": "x",
        "WS": " ",
        "EOF": "",
    }
    observed_cases = (
        (
            "implicit LI closure by next LI",
            ("UL", "LI", "TEXT", "LI", "TEXT", "/UL", "EOF"),
            [
                Element(
                    "ul",
                    children=[
                        Element("li", children=["x"]),
                        Element("li", children=["x"]),
                    ],
                )
            ],
        ),
        (
            "explicit LI closure and separator whitespace",
            ("OL", "LI", "TEXT", "/LI", "WS", "/OL", "EOF"),
            [Element("ol", children=[Element("li", children=["x"])])],
        ),
        (
            "whitespace belongs to an open item",
            ("WS", "UL", "LI", "WS", "/UL", "WS", "EOF"),
            [Element("ul", children=[Element("li", children=[" "])])],
        ),
    )
    for label, trace, expected in observed_cases:
        source = "".join(tag_source[event] for event in trace)
        actual = parse_html2_lists_1995(source)
        if actual != expected:
            raise RuntimeError(
                f"HWEB26 public replay {label}: {actual!r} != {expected!r}"
            )

    literal_cases = (
        (
            "ASCII casefold, CRLF and one-pass entity",
            "<oL>\r\n<lI>&amp;lt;</lI>\r\n</OL>",
            [Element("ol", children=[Element("li", children=["&lt;"])])],
        ),
        (
            "entity-produced less-than remains text",
            "<UL><LI>&lt;</UL>",
            [Element("ul", children=[Element("li", children=["<"])])],
        ),
    )
    for label, source, expected in literal_cases:
        actual = parse_html2_lists_1995(source)
        if actual != expected:
            raise RuntimeError(
                f"HWEB26 public replay {label}: {actual!r} != {expected!r}"
            )

    rejected_traces = (
        ("empty list", ("UL", "/UL", "EOF")),
        ("mismatched list end", ("UL", "LI", "/OL", "EOF")),
        ("missing list end", ("OL", "LI", "TEXT", "EOF")),
        ("orphan LI end", ("/LI", "UL", "LI", "/UL", "EOF")),
        ("text before root", ("TEXT", "UL", "LI", "/UL", "EOF")),
        (
            "second root",
            ("UL", "LI", "/UL", "OL", "LI", "/OL", "EOF"),
        ),
    )
    for label, trace in rejected_traces:
        source = "".join(tag_source[event] for event in trace)
        try:
            parse_html2_lists_1995(source)
        except ValueError:
            pass
        else:
            raise RuntimeError(f"HWEB26 public replay {label}: expected ValueError")

    try:
        parse_html2_lists_1995(None)
    except TypeError:
        pass
    else:
        raise RuntimeError("HWEB26 public replay wrong type: expected TypeError")
    return len(observed_cases) + len(literal_cases) + len(rejected_traces) + 1


def run() -> None:
    cases = (
        (
            "UL with omitted LI end and following LI",
            ("UL", "LI", "TEXT", "LI", "TEXT", "/UL", "EOF"),
            None,
            "SAT",
        ),
        (
            "EOF after next open LI rejected",
            ("OL", "LI", "TEXT", "/LI", "WS", "LI", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "OL with explicit LI end and matching root end",
            ("OL", "LI", "TEXT", "/LI", "WS", "/OL", "EOF"),
            None,
            "SAT",
        ),
        (
            "empty root rejected",
            ("UL", "/UL", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "empty root weakened rule",
            ("UL", "/UL", "EOF"),
            "allow-empty-root",
            "SAT",
        ),
        (
            "mismatched root end rejected",
            ("UL", "LI", "/OL", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "mismatched root end weakened rule",
            ("UL", "LI", "/OL", "EOF"),
            "allow-mismatched-root-end",
            "SAT",
        ),
        (
            "open root at EOF rejected",
            ("OL", "LI", "TEXT", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "open root at EOF weakened rule",
            ("OL", "LI", "TEXT", "EOF"),
            "allow-eof-with-open-root",
            "SAT",
        ),
        (
            "orphan LI end rejected",
            ("/LI", "UL", "LI", "/UL", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "orphan LI end weakened rule",
            ("/LI", "UL", "LI", "/UL", "EOF"),
            "allow-orphan-li-end",
            "SAT",
        ),
        (
            "non-whitespace before root rejected",
            ("TEXT", "UL", "LI", "/UL", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "one item and surrounding whitespace",
            ("WS", "UL", "LI", "WS", "/UL", "WS", "EOF"),
            None,
            "SAT",
        ),
        (
            "second root rejected",
            ("UL", "LI", "/UL", "OL", "LI", "/OL", "EOF"),
            None,
            "UNSAT",
        ),
    )
    for label, trace, mutant, expected in cases:
        _check(label, _solve(_model(trace, mutant=mutant)), expected)

    symbolic_cases = (
        (
            "baseline rejects accepted trace with no LI start",
            _model(forbid_events=("LI",)),
            "UNSAT",
        ),
        (
            "empty-root mutant admits accepted trace with no LI start",
            _model(forbid_events=("LI",), mutant="allow-empty-root"),
            "SAT",
        ),
        (
            "baseline requires root end before EOF",
            _model(forbid_events=("/UL", "/OL")),
            "UNSAT",
        ),
        (
            "open-root-at-EOF mutant accepts without a root end",
            _model(
                forbid_events=("/UL", "/OL"),
                mutant="allow-eof-with-open-root",
            ),
            "SAT",
        ),
        (
            "baseline refuses UL closed by OL",
            _model(require_events=("UL", "/OL"), forbid_events=("/UL",)),
            "UNSAT",
        ),
        (
            "mismatched-end mutant admits UL closed by OL",
            _model(
                require_events=("UL", "/OL"),
                forbid_events=("/UL",),
                mutant="allow-mismatched-root-end",
            ),
            "SAT",
        ),
        (
            "baseline accepts at most one root start",
            _model(require_two_root_starts=True),
            "UNSAT",
        ),
        (
            "second-root mutant admits two roots",
            _model(require_two_root_starts=True, mutant="allow-second-root"),
            "SAT",
        ),
    )
    for label, formula, expected in symbolic_cases:
        _check(label, _solve(formula), expected)
    replayed = _replay_public_api()
    print(
        "Go CDCL HWEB26 bounded transition models passed: list kind, nonempty "
        "root, implicit/explicit LI closure, matching required root end, and "
        "atomic rejection controls."
    )
    print(
        "Symbolic queries use 7 event slots and require acceptance; EOF is "
        "necessarily last. WS/TEXT are abstract; no scanner, character, "
        "entity, tree-value, or unbounded-source proof."
    )
    print(
        f"Pinned public API replay passed {replayed} cases against runtime "
        f"SHA-256 {EXPECTED_RUNTIME_SHA256}."
    )


if __name__ == "__main__":
    run()
