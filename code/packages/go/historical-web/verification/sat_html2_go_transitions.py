"""Bounded SAT checks over rows observed from Go's real private transition helper."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
SOURCE_FILES = (
    "code/packages/go/historical-web/html2_paragraphs_1995.go",
    "code/packages/go/historical-web/html_tags_1992.go",
)
BRIDGE = CODE / "packages/python/historical-web/verification/go_sat"

MODES = ("html2Outside", "html2Paragraph", "html2Heading")
EVENTS = (
    "html2StartParagraph",
    "html2EndParagraph",
    "html2StartHeading",
    "html2EndHeading",
    "html2EndInput",
)

# Independent HWEB06 transition expectations; values are (next mode, error kind,
# accepted). The SAT relation itself is constructed from the runtime probe.
SPEC: dict[tuple[str, str], tuple[str, str, bool]] = {
    ("html2Outside", "html2StartParagraph"): ("html2Paragraph", "", True),
    ("html2Outside", "html2EndParagraph"): ("html2Outside", "unmatched end tag", False),
    ("html2Outside", "html2StartHeading"): ("html2Heading", "", True),
    ("html2Outside", "html2EndHeading"): ("html2Outside", "unmatched end tag", False),
    ("html2Outside", "html2EndInput"): ("html2Outside", "", True),
    ("html2Paragraph", "html2StartParagraph"): ("html2Paragraph", "", True),
    ("html2Paragraph", "html2EndParagraph"): ("html2Outside", "", True),
    ("html2Paragraph", "html2StartHeading"): ("html2Heading", "", True),
    ("html2Paragraph", "html2EndHeading"): (
        "html2Paragraph",
        "unmatched end tag",
        False,
    ),
    ("html2Paragraph", "html2EndInput"): ("html2Outside", "", True),
    ("html2Heading", "html2StartParagraph"): (
        "html2Heading",
        "P cannot start inside H1",
        False,
    ),
    ("html2Heading", "html2EndParagraph"): ("html2Heading", "unmatched end tag", False),
    ("html2Heading", "html2StartHeading"): (
        "html2Heading",
        "H1 elements cannot nest",
        False,
    ),
    ("html2Heading", "html2EndHeading"): ("html2Outside", "", True),
    ("html2Heading", "html2EndInput"): (
        "html2Heading",
        "H1 requires an explicit closing tag",
        False,
    ),
}


class CNF:
    def __init__(self) -> None:
        self.count = 0
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        self.count += 1
        return self.count

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def exactly_one(self, literals: tuple[int, ...]) -> None:
        self.clause(*literals)
        for index, left in enumerate(literals):
            for right in literals[index + 1 :]:
                self.clause(-left, -right)

    def dimacs(self) -> str:
        lines = [f"p cnf {self.count} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _probe_source_table() -> dict[tuple[str, str], tuple[str, str, bool]]:
    # Ensure the scratch probe copies exact committed sources, not working copies.
    copied: dict[str, bytes] = {}
    for relative in SOURCE_FILES:
        source = CODE / relative.removeprefix("code/")
        committed = subprocess.run(
            ["git", "show", f"HEAD:{relative}"],
            cwd=REPO,
            capture_output=True,
            check=True,
        ).stdout
        if source.read_bytes() != committed:
            raise RuntimeError(
                f"{relative} differs from committed HEAD; commit runtime before proof"
            )
        copied[Path(relative).name] = committed

    probe_test = r"""package historicalweb

import (
    "encoding/json"
    "fmt"
    "testing"
)

func TestHWEB22TransitionProbe(t *testing.T) {
    for mode := html2Outside; mode <= html2Heading; mode++ {
        for event := html2StartParagraph; event <= html2EndInput; event++ {
            next, kind, accepted := html2Transition(mode, event)
            row, err := json.Marshal([]any{uint8(mode), uint8(event), uint8(next), string(kind), accepted})
            if err != nil { t.Fatal(err) }
            fmt.Printf("HWEB22_ROW %s\n", row)
        }
    }
    for mode := 0; mode < 256; mode++ {
        for event := 0; event < 256; event++ {
            if mode < 3 && event < 5 { continue }
            _, _, accepted := html2Transition(html2Mode(mode), html2Event(event))
            if accepted { t.Fatalf("accepted out-of-domain mode/event %d/%d", mode, event) }
        }
    }
}
"""
    with tempfile.TemporaryDirectory(prefix="hweb22-transition-") as directory:
        scratch = Path(directory)
        for filename, content in copied.items():
            (scratch / filename).write_bytes(content)
        (scratch / "go.mod").write_text("module hweb22-transition-probe\n\ngo 1.26\n")
        (scratch / "transition_probe_test.go").write_text(probe_test)
        go = os.environ.get("HWEB_GO", "go")
        result = subprocess.run(
            [go, "test", "-run", "^TestHWEB22TransitionProbe$", "-v"],
            cwd=scratch,
            text=True,
            capture_output=True,
            check=True,
            timeout=60,
        )
    rows: dict[tuple[str, str], tuple[str, str, bool]] = {}
    for line in result.stdout.splitlines():
        if not line.startswith("HWEB22_ROW "):
            continue
        mode, event, next_mode, kind, accepted = json.loads(
            line.removeprefix("HWEB22_ROW ")
        )
        rows[(MODES[mode], EVENTS[event])] = (MODES[next_mode], kind, accepted)
    if set(rows) != set(SPEC):
        raise RuntimeError(f"private helper probe emitted {len(rows)} of 15 rows")
    if rows != SPEC:
        for key, expected in SPEC.items():
            if rows.get(key) != expected:
                raise AssertionError(
                    f"runtime/spec transition mismatch {key}: "
                    f"{rows.get(key)!r} != {expected!r}"
                )
    return rows


def _model(
    table: dict[tuple[str, str], tuple[str, str, bool]],
    *,
    length: int,
    trace: tuple[str, ...] | None = None,
    mutant: tuple[str, str, str, str, bool] | None = None,
    seek_nonroot_final: bool = False,
) -> CNF:
    relation = dict(table)
    if mutant is not None:
        mode, event, next_mode, kind, accepted = mutant
        relation[(mode, event)] = (next_mode, kind, accepted)

    formula = CNF()
    states = [{mode: formula.var() for mode in MODES} for _ in range(length + 1)]
    events = [{event: formula.var() for event in EVENTS} for _ in range(length)]
    for row in states:
        formula.exactly_one(tuple(row.values()))
    for row in events:
        formula.exactly_one(tuple(row.values()))
    formula.clause(states[0]["html2Outside"])
    for slot in range(length):
        for mode in MODES:
            for event in EVENTS:
                next_mode, _kind, accepted = relation[(mode, event)]
                if accepted:
                    formula.clause(
                        -states[slot][mode],
                        -events[slot][event],
                        states[slot + 1][next_mode],
                    )
                else:
                    formula.clause(-states[slot][mode], -events[slot][event])
    formula.clause(events[-1]["html2EndInput"])
    for row in events[:-1]:
        formula.clause(-row["html2EndInput"])
    if trace is not None:
        if len(trace) != length:
            raise ValueError("fixed trace length mismatch")
        for slot, event in enumerate(trace):
            formula.clause(events[slot][event])
    if seek_nonroot_final:
        formula.clause(states[-1]["html2Paragraph"], states[-1]["html2Heading"])
    return formula


def _width_guard_model(width: int, *, omit_offset: bool) -> CNF:
    """Finite natural-number miter for width <= length-offset, values 0..15."""
    values = range(16)
    formula = CNF()
    lengths = {value: formula.var() for value in values}
    offsets = {value: formula.var() for value in values}
    formula.exactly_one(tuple(lengths.values()))
    formula.exactly_one(tuple(offsets.values()))
    for length in values:
        for offset in values:
            # simpleHTML2TagAt first proves 0 <= offset <= len(source).
            if offset > length:
                formula.clause(-lengths[length], -offsets[offset])
            # The real guard admits width <= length-offset. The negative
            # control weakens it to width <= length, forgetting offset.
            admitted = width <= length if omit_offset else width <= length - offset
            if not admitted:
                formula.clause(-lengths[length], -offsets[offset])
            # Ask for an admitted case where offset+width exceeds length.
            if offset + width <= length:
                formula.clause(-lengths[length], -offsets[offset])
    return formula


def _check_committed_range_guards() -> None:
    path = CODE / SOURCE_FILES[0].removeprefix("code/")
    source = path.read_text(encoding="utf-8")
    required = (
        "start < 0 || start > len(source) || start == len(source)",
        "if width > len(source)-start {",
        "len(text)-i >= 2",
        "len(text)-i >= 4",
        "len(text)-i >= 5",
    )
    for guard in required:
        if guard not in source:
            raise AssertionError(
                f"committed parser is missing expected bounded guard: {guard}"
            )


def _solve(formula: CNF) -> str:
    go = os.environ.get("HWEB_GO", "go")
    result = subprocess.run(
        [go, "run", "."],
        cwd=BRIDGE,
        input=formula.dimacs(),
        text=True,
        capture_output=True,
        check=True,
        timeout=45,
    )
    return result.stdout.strip().upper()


def run() -> None:
    table = _probe_source_table()
    _check_committed_range_guards()
    queries = (
        (
            "legal P/P/H1/end trace",
            _model(
                table,
                length=5,
                trace=(EVENTS[0], EVENTS[0], EVENTS[2], EVENTS[3], EVENTS[4]),
            ),
            "SAT",
        ),
        (
            "paragraph implicit EOF",
            _model(table, length=2, trace=(EVENTS[0], EVENTS[4])),
            "SAT",
        ),
        (
            "accepted trace must finish outside",
            _model(table, length=6, seek_nonroot_final=True),
            "UNSAT",
        ),
        (
            "baseline H1-at-EOF trace",
            _model(table, length=2, trace=(EVENTS[2], EVENTS[4])),
            "UNSAT",
        ),
        (
            "mutant accepts unclosed H1",
            _model(
                table,
                length=2,
                trace=(EVENTS[2], EVENTS[4]),
                mutant=("html2Heading", "html2EndInput", "html2Outside", "", True),
            ),
            "SAT",
        ),
        (
            "baseline nested-H1 trace",
            _model(table, length=4, trace=(EVENTS[2], EVENTS[2], EVENTS[3], EVENTS[4])),
            "UNSAT",
        ),
        (
            "mutant allows nested H1",
            _model(
                table,
                length=4,
                trace=(EVENTS[2], EVENTS[2], EVENTS[3], EVENTS[4]),
                mutant=("html2Heading", "html2StartHeading", "html2Heading", "", True),
            ),
            "SAT",
        ),
    )
    for label, formula, expected in queries:
        actual = _solve(formula)
        if actual != expected:
            raise AssertionError(
                f"{label}: solver returned {actual}, expected {expected}"
            )
    for width in (2, 3, 4, 5):
        actual = _solve(_width_guard_model(width, omit_offset=False))
        if actual != "UNSAT":
            raise AssertionError(
                f"width-{width} real guard admitted an overrun: {actual}"
            )
        actual = _solve(_width_guard_model(width, omit_offset=True))
        if actual != "SAT":
            raise AssertionError(
                f"width-{width} weakened guard lacked an overrun witness: {actual}"
            )
    print(
        "Go CDCL bounded HWEB22 helper relation: 3 modes x 5 events probed from exact committed Go source"
    )
    print(
        "Independent HWEB06 transition table matches every observed helper row; invalid uint8 mode/event pairs (65,521) are exhaustively rejected."
    )
    print(
        "SAT: legal transitions and implicit P-at-EOF; UNSAT: any accepted six-step trace ending outside root is impossible by the modeled EOF relation."
    )
    print(
        "Negative controls: SAT witnesses when H1-at-EOF rejection or nested-H1 rejection is weakened."
    )
    print(
        "Range checks: the real bounded guard is UNSAT for admitted overruns at widths 2/3/4/5; weakened length-only guard yields SAT witnesses."
    )
    print(
        "Range scope: general 4-bit natural-number guard model covers width 2 CRLF lookahead and width 3/4/5 tag spellings, plus committed-source checks; native-int safety follows from 0 <= start <= len and width <= len-start. Scanner offsets and full parser parity are checked separately by parity_html2_go.py."
    )
    print(
        "Scope: finite helper relation only; these checks do not prove scanner/parser equivalence."
    )


if __name__ == "__main__":
    run()
