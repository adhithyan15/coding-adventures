"""Bounded SAT and source-pinned API checks for HWEB28 document omission.

The transition relation models only the document shell and text-region
boundaries. It is not a general SGML parser or a proof of the Python runtime.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

EVENTS = (
    "WS",
    "TITLE_TEXT",
    "BODY_TEXT",
    "HTML_START",
    "HTML_END",
    "HEAD_START",
    "HEAD_END",
    "TITLE_START",
    "TITLE_END",
    "BODY_START",
    "BODY_END",
    "BAD",
    "EOF",
)
STATES = (
    "PRE",
    "HTML_OPEN",
    "HEAD_OPEN",
    "TITLE_OPEN",
    "AFTER_TITLE",
    "HEAD_CLOSED",
    "BODY_OPEN",
    "BODY_CLOSED",
    "HTML_CLOSED",
    "DONE",
)
SLOTS = 11
SOURCE_SHA256 = {
    "html2_document_shell_1995.py": (
        "79959b4ce0b06ea6a10e48eb737dce5d1b460e8c9fdf2bbf844f01580753849b"
    ),
    "html_tags_1992.py": (
        "81b39d2bc46f1917634559f2adbac7eb8fee77e94a83d38e79a4ec8fbcb3634d"
    ),
}


class CNF:
    """Small one-hot Tseitin encoder using signed DIMACS literals."""

    def __init__(self) -> None:
        self.next_variable = 1
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        value = self.next_variable
        self.next_variable += 1
        return value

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
    """Independent HWEB28 shell grammar with explicit inference boundaries."""
    table: dict[tuple[str, str], str] = {
        ("PRE", "WS"): "PRE",
        ("PRE", "HTML_START"): "HTML_OPEN",
        ("PRE", "HEAD_START"): "HEAD_OPEN",
        ("PRE", "TITLE_START"): "TITLE_OPEN",
        ("HTML_OPEN", "WS"): "HTML_OPEN",
        ("HTML_OPEN", "HEAD_START"): "HEAD_OPEN",
        ("HTML_OPEN", "TITLE_START"): "TITLE_OPEN",
        ("HEAD_OPEN", "WS"): "HEAD_OPEN",
        ("HEAD_OPEN", "TITLE_START"): "TITLE_OPEN",
        ("TITLE_OPEN", "TITLE_TEXT"): "TITLE_OPEN",
        ("TITLE_OPEN", "TITLE_END"): "AFTER_TITLE",
        ("AFTER_TITLE", "WS"): "AFTER_TITLE",
        ("AFTER_TITLE", "HEAD_END"): "HEAD_CLOSED",
        ("AFTER_TITLE", "BODY_START"): "BODY_OPEN",
        ("AFTER_TITLE", "BODY_TEXT"): "BODY_OPEN",
        ("AFTER_TITLE", "BODY_END"): "BODY_CLOSED",
        ("AFTER_TITLE", "HTML_END"): "HTML_CLOSED",
        ("AFTER_TITLE", "EOF"): "DONE",
        ("HEAD_CLOSED", "WS"): "HEAD_CLOSED",
        ("HEAD_CLOSED", "BODY_START"): "BODY_OPEN",
        ("HEAD_CLOSED", "BODY_TEXT"): "BODY_OPEN",
        ("HEAD_CLOSED", "BODY_END"): "BODY_CLOSED",
        ("HEAD_CLOSED", "HTML_END"): "HTML_CLOSED",
        ("HEAD_CLOSED", "EOF"): "DONE",
        ("BODY_OPEN", "WS"): "BODY_OPEN",
        ("BODY_OPEN", "BODY_TEXT"): "BODY_OPEN",
        ("BODY_OPEN", "BODY_END"): "BODY_CLOSED",
        ("BODY_OPEN", "HTML_END"): "HTML_CLOSED",
        ("BODY_OPEN", "EOF"): "DONE",
        ("BODY_CLOSED", "WS"): "BODY_CLOSED",
        ("BODY_CLOSED", "HTML_END"): "HTML_CLOSED",
        ("BODY_CLOSED", "EOF"): "DONE",
        ("HTML_CLOSED", "WS"): "HTML_CLOSED",
        ("HTML_CLOSED", "EOF"): "DONE",
    }
    return table


def _model(
    trace: tuple[str, ...] | None = None,
    *,
    mutant: str | None = None,
    require_events: tuple[str, ...] = (),
    forbid_events: tuple[str, ...] = (),
    require_two: str | None = None,
) -> CNF:
    if trace is not None and (not trace or len(trace) > SLOTS or trace[-1] != "EOF"):
        raise ValueError("fixed trace must fit the slots and end in EOF")
    slots = len(trace) if trace is not None else SLOTS
    formula = CNF()
    events = [{event: formula.var() for event in EVENTS} for _ in range(slots)]
    states = [{state: formula.var() for state in STATES} for _ in range(slots + 1)]
    for row in events:
        formula.exactly_one(tuple(row.values()))
    for row in states:
        formula.exactly_one(tuple(row.values()))
    formula.clause(states[0]["PRE"])

    if trace is not None:
        for slot, event in enumerate(trace):
            formula.clause(events[slot][event])
    else:
        formula.clause(events[-1]["EOF"])
        for row in events[:-1]:
            formula.clause(-row["EOF"])
    for event in require_events:
        formula.clause(*(row[event] for row in events))
    for event in forbid_events:
        for row in events:
            formula.clause(-row[event])
    if require_two is not None:
        occurrences = [row[require_two] for row in events]
        for skipped in range(len(occurrences)):
            formula.clause(
                *(
                    literal
                    for index, literal in enumerate(occurrences)
                    if index != skipped
                )
            )

    transitions = _transitions()
    if mutant == "allow-title-eof":
        transitions[("TITLE_OPEN", "EOF")] = "DONE"
    elif mutant == "allow-second-title":
        transitions[("AFTER_TITLE", "TITLE_START")] = "TITLE_OPEN"
    elif mutant == "allow-body-before-title":
        transitions[("PRE", "BODY_START")] = "BODY_OPEN"
        transitions[("BODY_OPEN", "TITLE_START")] = "TITLE_OPEN"
    elif mutant == "allow-head-end-before-title":
        transitions[("HEAD_OPEN", "HEAD_END")] = "HEAD_CLOSED"
        transitions[("HEAD_CLOSED", "TITLE_START")] = "TITLE_OPEN"
    elif mutant == "allow-trailing-body-text":
        transitions[("HTML_CLOSED", "BODY_TEXT")] = "HTML_CLOSED"
    elif mutant == "allow-reopen-html":
        transitions[("HTML_CLOSED", "HTML_START")] = "HTML_OPEN"
    elif mutant is not None:
        raise ValueError(f"unknown mutation: {mutant}")

    for slot in range(slots):
        for state in STATES:
            for event in EVENTS:
                next_state = transitions.get((state, event))
                if next_state is None:
                    formula.clause(-states[slot][state], -events[slot][event])
                else:
                    formula.clause(
                        -states[slot][state],
                        -events[slot][event],
                        states[slot + 1][next_state],
                    )
    formula.clause(states[-1]["DONE"])
    return formula


def _solve(formula: CNF) -> str:
    repo = Path(__file__).resolve().parents[5]
    bridge = repo / "code/packages/python/historical-web/verification/go_sat"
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


def _wrapper_trace(mask: int) -> tuple[str, ...]:
    trace: list[str] = []
    if mask & 1:
        trace.append("HTML_START")
    if mask & 4:
        trace.append("HEAD_START")
    trace.extend(("TITLE_START", "TITLE_END"))
    if mask & 8:
        trace.append("HEAD_END")
    if mask & 16:
        trace.append("BODY_START")
    if mask & 32:
        trace.append("BODY_END")
    if mask & 2:
        trace.append("HTML_END")
    trace.append("EOF")
    return tuple(trace)


def _replay_public_api() -> int:
    package = Path(__file__).resolve().parents[1]
    source_dir = package / "src/historical_web"
    for filename, expected_sha in SOURCE_SHA256.items():
        actual_sha = hashlib.sha256((source_dir / filename).read_bytes()).hexdigest()
        if actual_sha != expected_sha:
            raise RuntimeError(
                f"HWEB28 source {filename} SHA mismatch: "
                f"expected {expected_sha}, got {actual_sha}"
            )
    sys.path.insert(0, str(package / "src"))
    import historical_web
    from historical_web import Element
    from historical_web.html2_document_shell_1995 import (
        parse_html2_document_shell_1995 as module_parser,
    )

    parse_html2_document_shell_1995 = historical_web.parse_html2_document_shell_1995
    if parse_html2_document_shell_1995 is not module_parser:
        raise RuntimeError(
            "HWEB28 package parser export is not its pinned module function"
        )

    def expected(title: str | None, body: str | None) -> list[Element]:
        title_node = Element("title", children=[] if title is None else [title])
        head = Element("head", children=[title_node])
        body_node = Element("body", children=[] if body is None else [body])
        return [Element("html", children=[head, body_node])]

    accepted = (
        ("fully inferred shell", "<TITLE>Title</TITLE>Body", expected("Title", "Body")),
        (
            "fully explicit shell",
            "<HTML><HEAD><TITLE>Title</TITLE></HEAD><BODY>Body</BODY></HTML>",
            expected("Title", "Body"),
        ),
        ("empty title and inferred body", "<TITLE></TITLE>", expected(None, None)),
        (
            "inferred body separator boundary",
            "<TITLE>T</TITLE>  Body ",
            expected("T", "Body "),
        ),
        (
            "explicit body preserves boundary whitespace",
            "<TITLE>T</TITLE><BODY> Body </BODY>",
            expected("T", " Body "),
        ),
        (
            "written ends with omitted starts",
            "<TITLE>T</TITLE></HEAD></BODY></HTML>",
            expected("T", None),
        ),
        (
            "HTML title entity stays text",
            "<TITLE>&lt;BODY></TITLE>",
            expected("<BODY>", None),
        ),
        (
            "CRLF normalization and entity decoding",
            "<TITLE>A\r\n&amp;B</TITLE><BODY>C\r\nD</BODY>",
            expected("A\n&B", "C\nD"),
        ),
    )
    for label, input_text, want in accepted:
        got = parse_html2_document_shell_1995(input_text)
        if got != want:
            raise RuntimeError(f"public API {label}: {got!r} != {want!r}")

    wrapper_tags = {
        "HTML_START": "<HTML>",
        "HTML_END": "</HTML>",
        "HEAD_START": "<HEAD>",
        "HEAD_END": "</HEAD>",
        "TITLE_START": "<TITLE>",
        "TITLE_END": "</TITLE>",
        "BODY_START": "<BODY>",
        "BODY_END": "</BODY>",
        "EOF": "",
    }
    for mask in range(64):
        source_text = "".join(wrapper_tags[event] for event in _wrapper_trace(mask))
        got = parse_html2_document_shell_1995(source_text)
        want = expected(None, None)
        if got != want:
            raise RuntimeError(
                f"public API optional wrapper mask {mask:#04x}: {got!r} != {want!r}"
            )

    rejected = (
        ("missing title", ""),
        ("unclosed title", "<TITLE>x"),
        ("duplicate title", "<TITLE>x</TITLE><TITLE>y</TITLE>"),
        ("body before title", "<BODY><TITLE>x</TITLE>"),
        ("head end before title", "<HEAD></HEAD><TITLE>x</TITLE>"),
        ("trailing body content", "<TITLE>x</TITLE></HTML>tail"),
        ("unsupported markup", "<TITLE>x</TITLE><BODY><P>y</P></BODY>"),
    )
    for label, input_text in rejected:
        try:
            parse_html2_document_shell_1995(input_text)
        except ValueError:
            continue
        raise RuntimeError(f"public API {label}: expected ValueError")
    try:
        parse_html2_document_shell_1995(None)
    except TypeError:
        pass
    else:
        raise RuntimeError("public API type rejection: expected TypeError")
    return len(accepted) + 64 + len(rejected) + 1


def run() -> None:
    fixed = (
        (
            "minimal required TITLE with inferred body",
            ("TITLE_START", "TITLE_TEXT", "TITLE_END", "EOF"),
            None,
            "SAT",
        ),
        (
            "all shell tags explicit",
            (
                "HTML_START",
                "HEAD_START",
                "TITLE_START",
                "TITLE_TEXT",
                "TITLE_END",
                "HEAD_END",
                "BODY_START",
                "BODY_TEXT",
                "BODY_END",
                "HTML_END",
                "EOF",
            ),
            None,
            "SAT",
        ),
        (
            "omitted body end and inferred HEAD close",
            (
                "HTML_START",
                "HEAD_START",
                "TITLE_START",
                "TITLE_END",
                "BODY_START",
                "BODY_TEXT",
                "HTML_END",
                "EOF",
            ),
            None,
            "SAT",
        ),
        (
            "empty explicit body with omitted HEAD end",
            ("TITLE_START", "TITLE_END", "BODY_START", "BODY_END", "EOF"),
            None,
            "SAT",
        ),
        ("missing TITLE rejected", ("EOF",), None, "UNSAT"),
        ("early EOF inside TITLE rejected", ("TITLE_START", "EOF"), None, "UNSAT"),
        (
            "early TITLE EOF mutant witness",
            ("TITLE_START", "EOF"),
            "allow-title-eof",
            "SAT",
        ),
        (
            "duplicate TITLE rejected",
            ("TITLE_START", "TITLE_END", "TITLE_START", "TITLE_END", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "duplicate TITLE end rejected",
            ("TITLE_START", "TITLE_END", "TITLE_END", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "duplicate TITLE mutant witness",
            ("TITLE_START", "TITLE_END", "TITLE_START", "TITLE_END", "EOF"),
            "allow-second-title",
            "SAT",
        ),
        (
            "BODY before TITLE rejected",
            ("BODY_START", "TITLE_START", "TITLE_END", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "BODY before TITLE mutant witness",
            ("BODY_START", "TITLE_START", "TITLE_END", "EOF"),
            "allow-body-before-title",
            "SAT",
        ),
        (
            "HEAD end before TITLE rejected",
            ("HEAD_START", "HEAD_END", "TITLE_START", "TITLE_END", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "early HEAD end mutant witness",
            ("HEAD_START", "HEAD_END", "TITLE_START", "TITLE_END", "EOF"),
            "allow-head-end-before-title",
            "SAT",
        ),
        (
            "content after HTML end rejected",
            ("TITLE_START", "TITLE_END", "HTML_END", "BODY_TEXT", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "HTML cannot reopen after its end",
            (
                "TITLE_START",
                "TITLE_END",
                "HTML_END",
                "HTML_START",
                "EOF",
            ),
            None,
            "UNSAT",
        ),
        (
            "reopened HTML mutant witness",
            (
                "TITLE_START",
                "TITLE_END",
                "HTML_END",
                "HTML_START",
                "TITLE_START",
                "TITLE_END",
                "EOF",
            ),
            "allow-reopen-html",
            "SAT",
        ),
        (
            "trailing content mutant witness",
            ("TITLE_START", "TITLE_END", "HTML_END", "BODY_TEXT", "EOF"),
            "allow-trailing-body-text",
            "SAT",
        ),
        (
            "unsupported markup rejected",
            ("TITLE_START", "TITLE_END", "BAD", "EOF"),
            None,
            "UNSAT",
        ),
    )
    for label, trace, mutant, expected in fixed:
        _check(label, _solve(_model(trace, mutant=mutant)), expected)
    for mask in range(64):
        _check(
            f"optional shell wrapper combination {mask:#04x}",
            _solve(_model(_wrapper_trace(mask))),
            "SAT",
        )

    symbolic = (
        (
            "optional wrapper tags may all be omitted",
            _model(
                forbid_events=(
                    "HTML_START",
                    "HTML_END",
                    "HEAD_START",
                    "HEAD_END",
                    "BODY_START",
                    "BODY_END",
                ),
                require_events=("TITLE_START", "TITLE_END"),
            ),
            "SAT",
        ),
        (
            "accepted shell without TITLE start is impossible",
            _model(forbid_events=("TITLE_START",)),
            "UNSAT",
        ),
        (
            "accepted shell with TITLE start but no close is impossible",
            _model(require_events=("TITLE_START",), forbid_events=("TITLE_END",)),
            "UNSAT",
        ),
        (
            "accepted shell with duplicate TITLE starts is impossible",
            _model(require_two="TITLE_START"),
            "UNSAT",
        ),
        (
            "duplicate-title mutant has bounded witness",
            _model(require_two="TITLE_START", mutant="allow-second-title"),
            "SAT",
        ),
    )
    for label, formula, expected in symbolic:
        _check(label, _solve(formula), expected)

    replayed = _replay_public_api()
    print(
        "Go CDCL bounded HWEB28 shell model passed: optional wrappers, one "
        "complete TITLE, ordered BODY inference, EOF and terminal-content controls."
    )
    print(
        f"Pinned public API replay passed {replayed} cases against runtime "
        f"SHA-256 {SOURCE_SHA256['html2_document_shell_1995.py']}. "
        "This is finite conformance evidence, "
        "not a general SGML proof."
    )


if __name__ == "__main__":
    run()
