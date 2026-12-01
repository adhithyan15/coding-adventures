"""Source-probed finite SAT checks for the Go HWEB32 document shell.

The model covers structural shell events. Text classification and tree building
remain scanner/runtime responsibilities; the exact helper and tag scanner are
probed from committed Go source below.
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
BRIDGE = CODE / "packages/python/historical-web/verification/go_sat"

SOURCE_FILES = {
    "html2_document_shell_1995.go": (
        "2b6bcc17a73bb2650c152ae6e3d968bcd45d527eb3d0e405b1fa64ccab85af0c"
    ),
    "html_tags_1992.go": (
        "07e34ded87059c8ac64844bce2e4526aeee2d9b193ff0d40dc8e026e76ebacdc"
    ),
    "html2_paragraphs_1995.go": (
        "daa37a74a500f66d209bae659f1bd03900f92f33d029d5254c9ca84a15c6ce7a"
    ),
}

STATES = (
    "html2ShellBeforeShell",
    "html2ShellAfterHTMLStart",
    "html2ShellAfterHEADStart",
    "html2ShellInTitle",
    "html2ShellAfterTitle",
    "html2ShellAfterHEADEnd",
    "html2ShellInBody",
    "html2ShellAfterBody",
    "html2ShellClosed",
)
EVENTS = (
    "html2ShellHTMLStart",
    "html2ShellHTMLEnd",
    "html2ShellHEADStart",
    "html2ShellHEADEnd",
    "html2ShellTITLEStart",
    "html2ShellTITLEEnd",
    "html2ShellBODYStart",
    "html2ShellBODYEnd",
    "html2ShellInferredBodyText",
    "html2ShellEOF",
)
INVALID = "invalid shell transition"
UNCLOSED = "TITLE is required and must close explicitly"
TAG_SPEC = (
    ("<HTML>", "html2ShellHTMLStart"),
    ("</HTML>", "html2ShellHTMLEnd"),
    ("<HEAD>", "html2ShellHEADStart"),
    ("</HEAD>", "html2ShellHEADEnd"),
    ("<TITLE>", "html2ShellTITLEStart"),
    ("</TITLE>", "html2ShellTITLEEnd"),
    ("<BODY>", "html2ShellBODYStart"),
    ("</BODY>", "html2ShellBODYEnd"),
)


class CNF:
    """One-hot Tseitin clauses for the existing Go CDCL bridge."""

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


def _independent_spec() -> dict[tuple[str, str], tuple[str, str, bool]]:
    relation = {
        (state, event): (state, INVALID, False) for state in STATES for event in EVENTS
    }

    def allow(state: str, event: str, next_state: str) -> None:
        relation[(state, event)] = (next_state, "", True)

    for state in (STATES[0], STATES[1], STATES[2], STATES[3]):
        relation[(state, "html2ShellEOF")] = (state, UNCLOSED, False)
    for state in (STATES[4], STATES[5], STATES[6], STATES[7], STATES[8]):
        allow(state, "html2ShellEOF", state)

    allow(STATES[0], EVENTS[0], STATES[1])
    allow(STATES[0], EVENTS[2], STATES[2])
    allow(STATES[0], EVENTS[4], STATES[3])
    allow(STATES[1], EVENTS[2], STATES[2])
    allow(STATES[1], EVENTS[4], STATES[3])
    allow(STATES[2], EVENTS[4], STATES[3])
    allow(STATES[3], EVENTS[5], STATES[4])
    allow(STATES[4], EVENTS[3], STATES[5])
    for state in (STATES[4], STATES[5]):
        allow(state, EVENTS[6], STATES[6])
        allow(state, EVENTS[8], STATES[6])
        allow(state, EVENTS[7], STATES[7])
    allow(STATES[6], EVENTS[7], STATES[7])
    for state in (STATES[4], STATES[5], STATES[6], STATES[7]):
        allow(state, EVENTS[1], STATES[8])
    return relation


def _reachable_states(
    relation: dict[tuple[str, str], tuple[str, str, bool]],
) -> frozenset[str]:
    reached = {STATES[0]}
    frontier = [STATES[0]]
    while frontier:
        state = frontier.pop()
        for event in EVENTS[:-1]:
            next_state, _kind, accepted = relation[(state, event)]
            if accepted and next_state not in reached:
                reached.add(next_state)
                frontier.append(next_state)
    return frozenset(reached)


def _copy_committed_sources() -> dict[str, bytes]:
    copied: dict[str, bytes] = {}
    for filename, expected_hash in SOURCE_FILES.items():
        relative = f"code/packages/go/historical-web/{filename}"
        committed = subprocess.run(
            ["git", "show", f"HEAD:{relative}"],
            cwd=REPO,
            capture_output=True,
            check=True,
        ).stdout
        source = PACKAGE / filename
        actual = source.read_bytes()
        if actual != committed:
            raise RuntimeError(f"{relative} is not the committed HEAD source")
        actual_hash = hashlib.sha256(actual).hexdigest()
        if actual_hash != expected_hash:
            raise RuntimeError(
                f"{filename} SHA mismatch: expected {expected_hash}, got {actual_hash}"
            )
        copied[filename] = committed
    return copied


def _source_probe() -> tuple[dict[tuple[str, str], tuple[str, str, bool]], int]:
    copied = _copy_committed_sources()
    test_source = r"""package historicalweb

import (
    "encoding/json"
    "fmt"
    "strings"
    "testing"
)

func TestHWEB32SourceProbe(t *testing.T) {
    for state := html2ShellBeforeShell; state <= html2ShellClosed; state++ {
        for event := html2ShellHTMLStart; event <= html2ShellEOF; event++ {
            next, kind, valid := html2ShellTransition(state, event)
            row, err := json.Marshal([]any{uint8(state), uint8(event), uint8(next), string(kind), valid})
            if err != nil { t.Fatal(err) }
            fmt.Printf("HWEB32_ROW %s\n", row)
        }
    }
    for state := 0; state < 256; state++ {
        for event := 0; event < 256; event++ {
            if state < 9 && event < 10 { continue }
            _, _, valid := html2ShellTransition(html2ShellState(state), html2ShellEvent(event))
            if valid { t.Fatalf("accepted out-of-domain state/event %d/%d", state, event) }
        }
    }

    expectedNames := []string{"<HTML>", "</HTML>", "<HEAD>", "</HEAD>", "<TITLE>", "</TITLE>", "<BODY>", "</BODY>"}
    if len(html2ShellTags) != len(expectedNames) { t.Fatalf("tag count %d", len(html2ShellTags)) }
    probeCount := 0
    for index, tag := range html2ShellTags {
        if tag.name != expectedNames[index] { t.Fatalf("tag spelling %q != %q", tag.name, expectedNames[index]) }
        width := len(tag.name)
        if width < 6 || width > 8 { t.Fatalf("unexpected tag width %d", width) }
        for offset := -1; offset <= width+1; offset++ {
            for available := 0; available <= width+1; available++ {
                prefix := strings.Repeat("x", max(offset, 0))
                source := prefix + tag.name[:min(available, width)]
                if available > width { source += strings.Repeat("z", available-width) }
                event, end, ok := html2ShellTagAt(source, offset)
                if offset >= 0 && available >= width {
                    if !ok || event != tag.event || end != offset+width { t.Fatalf("tag mismatch %q offset=%d available=%d: %d %d %v", tag.name, offset, available, event, end, ok) }
                } else if ok {
                    t.Fatalf("truncated/out-of-range tag accepted %q offset=%d available=%d", tag.name, offset, available)
                }
                probeCount++
            }
        }
        lower := strings.ToLower(tag.name)
        event, end, ok := html2ShellTagAt(lower+"x", 0)
        if !ok || event != tag.event || end != width { t.Fatalf("case-fold tag mismatch %q", tag.name) }
        probeCount++
        for start := -1; start <= width+2; start++ {
            _, _, ok := html2ShellTagAt(tag.name, start)
            if start == 0 {
                if !ok { t.Fatalf("exact tag rejected at start zero: %q", tag.name) }
            } else if ok {
                t.Fatalf("unexpected tag match at index %d in %q", start, tag.name)
            }
            probeCount++
        }
    }

    var element Element
    element.Children = make([]Node, 0)
    raw := string([]byte{'A', 0xff, '\r', '\n'}) + "&lt;&amp;lt;&amp;amp;gt;"
    html2AppendText(&element, raw)
    got := element.Children[0].(TextNode).Text
    want := string([]byte{'A', 0xff, '\n'}) + "<&lt;&amp;gt;"
    if got != want { t.Fatalf("shared HWEB00 appender mismatch: got %q want %q", got, want) }
}
"""
    with tempfile.TemporaryDirectory(prefix="hweb32-shell-probe-") as directory:
        scratch = Path(directory)
        for filename, content in copied.items():
            (scratch / filename).write_bytes(content)
        (scratch / "go.mod").write_text("module hweb32-shell-probe\n\ngo 1.26\n")
        (scratch / "source_probe_test.go").write_text(test_source)
        result = subprocess.run(
            [
                os.environ.get("HWEB_GO", "go"),
                "test",
                "-run",
                "^TestHWEB32SourceProbe$",
                "-v",
            ],
            cwd=scratch,
            text=True,
            capture_output=True,
            check=False,
            timeout=90,
            env={**os.environ, "GOTOOLCHAIN": "local"},
        )
        if result.returncode != 0:
            raise RuntimeError(
                f"exact-source Go probe failed:\n{result.stdout}\n{result.stderr}"
            )
    observed: dict[tuple[str, str], tuple[str, str, bool]] = {}
    for line in result.stdout.splitlines():
        if not line.startswith("HWEB32_ROW "):
            continue
        state, event, next_state, kind, valid = json.loads(
            line.removeprefix("HWEB32_ROW ")
        )
        observed[(STATES[state], EVENTS[event])] = (STATES[next_state], kind, valid)

    expected = _independent_spec()
    if observed != expected:
        differences = [
            (key, observed.get(key), value)
            for key, value in expected.items()
            if observed.get(key) != value
        ]
        raise RuntimeError(
            f"source helper differs from independent spec rows: {differences}"
        )
    reachable = _reachable_states(observed)
    if reachable != frozenset(STATES):
        raise RuntimeError(
            f"expected each shell state reachable, got {sorted(reachable)}"
        )
    tag_count = sum(
        (len(spelling) + 3) * (len(spelling) + 2) + 1 + len(spelling) + 4
        for spelling, _ in TAG_SPEC
    )
    return observed, tag_count


def _model(
    table: dict[tuple[str, str], tuple[str, str, bool]],
    *,
    length: int,
    trace: tuple[str, ...] | None = None,
    mutant: str | None = None,
    require_events: tuple[str, ...] = (),
    forbid_events: tuple[str, ...] = (),
    require_two: str | None = None,
) -> CNF:
    relation = {key: value for key, value in table.items()}
    if mutant == "allow-title-omission":
        for state in (STATES[0], STATES[1], STATES[2], STATES[3]):
            relation[(state, "html2ShellEOF")] = (state, "", True)
    elif mutant == "allow-second-title":
        relation[(STATES[4], "html2ShellTITLEStart")] = (STATES[3], "", True)
    elif mutant is not None:
        raise ValueError(f"unknown mutant: {mutant}")

    if trace is not None and len(trace) != length:
        raise ValueError("fixed trace length mismatch")
    formula = CNF()
    all_states = (*STATES, "DONE")
    states = [{state: formula.var() for state in all_states} for _ in range(length + 1)]
    events = [{event: formula.var() for event in EVENTS} for _ in range(length)]
    for row in states:
        formula.exactly_one(tuple(row.values()))
    for row in events:
        formula.exactly_one(tuple(row.values()))
    formula.clause(states[0][STATES[0]])

    for slot in range(length):
        for state in STATES:
            for event in EVENTS:
                next_state, _kind, accepted = relation[(state, event)]
                if not accepted:
                    formula.clause(-states[slot][state], -events[slot][event])
                    continue
                if event == "html2ShellEOF":
                    next_state = "DONE"
                formula.clause(
                    -states[slot][state],
                    -events[slot][event],
                    states[slot + 1][next_state],
                )
        for event in EVENTS:
            formula.clause(-states[slot]["DONE"], -events[slot][event])
    formula.clause(states[-1]["DONE"])
    formula.clause(events[-1]["html2ShellEOF"])
    for row in events[:-1]:
        formula.clause(-row["html2ShellEOF"])
    if trace is not None:
        for slot, event in enumerate(trace):
            formula.clause(events[slot][event])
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
    return formula


def _width_model(width: int, *, weakened: bool, seek_violation: bool) -> CNF:
    """Natural-number guard miter for 0 <= start < length <= 31."""
    values = range(32)
    formula = CNF()
    lengths = {value: formula.var() for value in values}
    offsets = {value: formula.var() for value in values}
    formula.exactly_one(tuple(lengths.values()))
    formula.exactly_one(tuple(offsets.values()))
    for length in values:
        for offset in values:
            admitted = offset < length and (
                width <= length if weakened else width <= length - offset
            )
            if not admitted or (seek_violation and offset + width <= length):
                formula.clause(-lengths[length], -offsets[offset])
    return formula


def _solve(formula: CNF) -> str:
    result = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "."],
        cwd=BRIDGE,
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


def run() -> None:
    table, tag_probe_count = _source_probe()
    queries = (
        (
            "fully omitted shell",
            ("html2ShellTITLEStart", "html2ShellTITLEEnd", "html2ShellEOF"),
            None,
            "SAT",
        ),
        (
            "fully explicit shell",
            (
                "html2ShellHTMLStart",
                "html2ShellHEADStart",
                "html2ShellTITLEStart",
                "html2ShellTITLEEnd",
                "html2ShellHEADEnd",
                "html2ShellBODYStart",
                "html2ShellBODYEnd",
                "html2ShellHTMLEnd",
                "html2ShellEOF",
            ),
            None,
            "SAT",
        ),
        (
            "written ends with omitted starts",
            (
                "html2ShellTITLEStart",
                "html2ShellTITLEEnd",
                "html2ShellHEADEnd",
                "html2ShellBODYEnd",
                "html2ShellHTMLEnd",
                "html2ShellEOF",
            ),
            None,
            "SAT",
        ),
        (
            "inferred body text",
            (
                "html2ShellTITLEStart",
                "html2ShellTITLEEnd",
                "html2ShellInferredBodyText",
                "html2ShellEOF",
            ),
            None,
            "SAT",
        ),
        ("missing title", ("html2ShellEOF",), None, "UNSAT"),
        ("title must close", ("html2ShellTITLEStart", "html2ShellEOF"), None, "UNSAT"),
        (
            "second title",
            (
                "html2ShellTITLEStart",
                "html2ShellTITLEEnd",
                "html2ShellTITLEStart",
                "html2ShellTITLEEnd",
                "html2ShellEOF",
            ),
            None,
            "UNSAT",
        ),
        (
            "second-title mutant witness",
            (
                "html2ShellTITLEStart",
                "html2ShellTITLEEnd",
                "html2ShellTITLEStart",
                "html2ShellTITLEEnd",
                "html2ShellEOF",
            ),
            "allow-second-title",
            "SAT",
        ),
    )
    for label, trace, mutant, expected in queries:
        _check(
            label,
            _solve(_model(table, length=len(trace), trace=trace, mutant=mutant)),
            expected,
        )

    _check(
        "symbolic run requires TITLE",
        _solve(_model(table, length=3, forbid_events=("html2ShellTITLEStart",))),
        "UNSAT",
    )
    _check(
        "title-omission symbolic mutant",
        _solve(
            _model(
                table,
                length=3,
                forbid_events=("html2ShellTITLEStart",),
                mutant="allow-title-omission",
            )
        ),
        "SAT",
    )

    for width in (6, 7, 8):
        _check(
            f"width {width} admits legal span",
            _solve(_width_model(width, weakened=False, seek_violation=False)),
            "SAT",
        )
        _check(
            f"width {width} bounds read",
            _solve(_width_model(width, weakened=False, seek_violation=True)),
            "UNSAT",
        )
        _check(
            f"width {width} offset mutant witness",
            _solve(_width_model(width, weakened=True, seek_violation=True)),
            "SAT",
        )

    print(
        f"Go source probe matched all {len(STATES) * len(EVENTS)} reachable "
        f"state/event rows, rejected all {256 * 256 - len(STATES) * len(EVENTS)} "
        f"out-of-domain enum pairs, and passed {tag_probe_count} tag scanner "
        "boundary/case probes."
    )
    print(
        "Bounded shell SAT passed 8 traces and 2 symbolic TITLE queries; width "
        "6/7/8 subtraction guards had legal SAT, out-of-bounds UNSAT, and "
        "weakened-offset SAT controls."
    )


if __name__ == "__main__":
    run()
