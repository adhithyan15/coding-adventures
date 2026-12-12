"""Bounded SAT and exact-source probes for HWEB27 Go list transitions.

The SAT relation is assembled from rows emitted by the committed private Go
transition helper, then compared with an independent HWEB27 table. It checks a
bounded structural abstraction; the separate public assurance suite owns
finite byte/string parser conformance.
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import tempfile
from dataclasses import dataclass
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
BRIDGE = CODE / "packages/python/historical-web/verification/go_sat"
SOURCE_FILES = (
    "code/packages/go/historical-web/html2_lists_1995.go",
    "code/packages/go/historical-web/html2_paragraphs_1995.go",
    "code/packages/go/historical-web/html_tags_1992.go",
)
EXPECTED_RUNTIME_SHA256 = (
    "48b9b4180b57fcb71b22734ea218aedf15af9fae2179f7ada08943d375f73eed"
)

STATES = ("NoRoot", "BeforeItem", "InItem", "BetweenItems", "Closed")
EVENTS = (
    "StartUL",
    "EndUL",
    "StartOL",
    "EndOL",
    "StartLI",
    "EndLI",
    "EOF",
)
ROOTS = ("ul", "ol")
NODES = ("NoRoot", *(f"{phase}:{root}" for root in ROOTS for phase in STATES[1:]))


@dataclass(frozen=True)
class Transition:
    next_state: str
    error_kind: str
    accepted: bool


class CNF:
    """Tseitin encoder for small gates and unsigned bit-vector relations."""

    def __init__(self) -> None:
        self.next_variable = 1
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        value = self.next_variable
        self.next_variable += 1
        return value

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def constant(self, value: bool) -> int:
        literal = self.var()
        self.clause(literal if value else -literal)
        return literal

    def and_gate(self, left: int, right: int) -> int:
        out = self.var()
        self.clause(-out, left)
        self.clause(-out, right)
        self.clause(out, -left, -right)
        return out

    def or_gate(self, left: int, right: int) -> int:
        out = self.var()
        self.clause(-left, out)
        self.clause(-right, out)
        self.clause(left, right, -out)
        return out

    def and_many(self, literals: list[int]) -> int:
        result = literals[0]
        for literal in literals[1:]:
            result = self.and_gate(result, literal)
        return result

    def or_many(self, literals: list[int]) -> int:
        result = literals[0]
        for literal in literals[1:]:
            result = self.or_gate(result, literal)
        return result

    def dimacs(self) -> str:
        lines = [f"p cnf {self.next_variable - 1} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _expect_transition(state: str, event: str, root: str) -> Transition:
    if state == "NoRoot":
        if event in ("StartUL", "StartOL"):
            return Transition("BeforeItem", "", True)
        if event in ("EndUL", "EndOL"):
            return Transition("NoRoot", "unmatched list end", False)
        if event in ("StartLI", "EndLI"):
            return Transition("NoRoot", "item outside list", False)
        return Transition("NoRoot", "unclosed list", False)

    if state == "Closed":
        if event in ("StartUL", "StartOL"):
            return Transition("Closed", "multiple roots", False)
        if event in ("EndUL", "EndOL"):
            return Transition("Closed", "unmatched list end", False)
        if event in ("StartLI", "EndLI"):
            return Transition("Closed", "item outside list", False)
        return Transition("Closed", "", True)

    phase = state
    if event in ("StartUL", "StartOL"):
        return Transition(state, "nested list", False)
    if event in ("EndUL", "EndOL"):
        end_root = "ul" if event == "EndUL" else "ol"
        if end_root != root:
            return Transition(state, "mismatched list end", False)
        if phase == "BeforeItem":
            return Transition(state, "empty list", False)
        return Transition("Closed", "", True)
    if event == "StartLI":
        return Transition("InItem", "", True)
    if event == "EndLI":
        if phase != "InItem":
            return Transition(state, "unmatched item end", False)
        return Transition("BetweenItems", "", True)
    return Transition(state, "unclosed list", False)


GO_PROBE = r"""package historicalweb

import (
    "encoding/json"
    "fmt"
    "math"
    "testing"
)

func h27StateName(value html2ListsState) string {
    switch value {
    case html2ListsNoRoot: return "NoRoot"
    case html2ListsBeforeItem: return "BeforeItem"
    case html2ListsInItem: return "InItem"
    case html2ListsBetweenItems: return "BetweenItems"
    case html2ListsClosed: return "Closed"
    default: return fmt.Sprintf("invalid-state-%d", value)
    }
}

func h27EventName(value html2ListsEvent) string {
    switch value {
    case html2ListsStartUL: return "StartUL"
    case html2ListsEndUL: return "EndUL"
    case html2ListsStartOL: return "StartOL"
    case html2ListsEndOL: return "EndOL"
    case html2ListsStartLI: return "StartLI"
    case html2ListsEndLI: return "EndLI"
    case html2ListsEOF: return "EOF"
    default: return fmt.Sprintf("invalid-event-%d", value)
    }
}

func TestHWEB27TransitionAndTagProbe(t *testing.T) {
    contexts := []struct { state html2ListsState; root string }{
        {html2ListsNoRoot, ""},
        {html2ListsBeforeItem, "ul"}, {html2ListsBeforeItem, "ol"},
        {html2ListsInItem, "ul"}, {html2ListsInItem, "ol"},
        {html2ListsBetweenItems, "ul"}, {html2ListsBetweenItems, "ol"},
        {html2ListsClosed, "ul"}, {html2ListsClosed, "ol"},
    }
    for _, context := range contexts {
        for event := html2ListsStartUL; event <= html2ListsEOF; event++ {
            next, kind, accepted := html2ListsTransition(context.state, event, context.root)
            row, err := json.Marshal([]any{
                h27StateName(context.state), context.root, h27EventName(event),
                h27StateName(next), string(kind), accepted,
            })
            if err != nil { t.Fatal(err) }
            fmt.Printf("HWEB27_ROW %s\n", row)
        }
    }

    validStates := map[uint8]bool{uint8(html2ListsNoRoot): true, uint8(html2ListsBeforeItem): true,
        uint8(html2ListsInItem): true, uint8(html2ListsBetweenItems): true, uint8(html2ListsClosed): true}
    validEvents := map[uint8]bool{uint8(html2ListsStartUL): true, uint8(html2ListsEndUL): true,
        uint8(html2ListsStartOL): true, uint8(html2ListsEndOL): true, uint8(html2ListsStartLI): true,
        uint8(html2ListsEndLI): true, uint8(html2ListsEOF): true}
    for state := 0; state < 256; state++ {
        for event := 0; event < 256; event++ {
            if validStates[uint8(state)] && validEvents[uint8(event)] { continue }
            for _, root := range []string{"", "ul", "ol"} {
                _, _, accepted := html2ListsTransition(html2ListsState(state), html2ListsEvent(event), root)
                if accepted { t.Fatalf("accepted out-of-domain state/event/root %d/%d/%q", state, event, root) }
            }
        }
    }

    for _, tag := range html2ListsTags {
        for size := 0; size < len(tag.name); size++ {
            event, end, ok := html2ListsTagAt(tag.name[:size], 0)
            if ok || event != 0 || end != 0 { t.Fatalf("accepted truncated %q length %d", tag.name, size) }
        }
        event, end, ok := html2ListsTagAt(tag.name, 0)
        if !ok || event != tag.event || end != len(tag.name) { t.Fatalf("tag probe mismatch for %q", tag.name) }
        source := "x" + tag.name
        event, end, ok = html2ListsTagAt(source, 1)
        if !ok || event != tag.event || end != len(source) { t.Fatalf("tail probe mismatch for %q", tag.name) }
        for _, start := range []int{-1, len(source), len(source)+1, math.MaxInt} {
            event, end, ok = html2ListsTagAt(source, start)
            if ok || event != 0 || end != start { t.Fatalf("invalid start %d accepted for %q", start, tag.name) }
        }
    }
    fmt.Println("HWEB27_TAG_GUARDS_OK")
}
"""


def _source_probe() -> dict[tuple[str, str, str], Transition]:
    exact_sources: dict[str, bytes] = {}
    for relative in SOURCE_FILES:
        committed = subprocess.run(
            ["git", "show", f"HEAD:{relative}"],
            cwd=REPO,
            capture_output=True,
            check=True,
        ).stdout
        local_path = REPO / relative
        local = local_path.read_bytes()
        if local != committed:
            raise RuntimeError(f"{relative} differs from committed HEAD")
        exact_sources[Path(relative).name] = committed

    runtime_path = REPO / SOURCE_FILES[0]
    digest = hashlib.sha256(runtime_path.read_bytes()).hexdigest()
    if digest != EXPECTED_RUNTIME_SHA256:
        raise RuntimeError(
            f"runtime SHA-256 mismatch: expected {EXPECTED_RUNTIME_SHA256}, got {digest}"
        )

    with tempfile.TemporaryDirectory(prefix="hweb27-go-transition-") as temp_name:
        scratch = Path(temp_name)
        for filename, contents in exact_sources.items():
            (scratch / filename).write_bytes(contents)
        (scratch / "go.mod").write_text("module hweb27-transition-probe\n\ngo 1.26\n")
        (scratch / "transition_probe_test.go").write_text(GO_PROBE)
        go = os.environ.get("HWEB_GO", "go")
        result = subprocess.run(
            [go, "test", "-run", "^TestHWEB27TransitionAndTagProbe$", "-v"],
            cwd=scratch,
            text=True,
            capture_output=True,
            check=True,
            timeout=120,
            env={**os.environ, "GOTOOLCHAIN": "local"},
        )

    rows: dict[tuple[str, str, str], Transition] = {}
    for line in result.stdout.splitlines():
        if line == "HWEB27_TAG_GUARDS_OK":
            continue
        if not line.startswith("HWEB27_ROW "):
            continue
        state, root, event, next_state, error_kind, accepted = json.loads(
            line.removeprefix("HWEB27_ROW ")
        )
        rows[(state, root, event)] = Transition(next_state, error_kind, accepted)

    expected_contexts = [("NoRoot", "")]
    expected_contexts.extend((state, root) for root in ROOTS for state in STATES[1:])
    expected_keys = {
        (state, root, event) for state, root in expected_contexts for event in EVENTS
    }
    if set(rows) != expected_keys:
        raise RuntimeError(
            f"private Go probe emitted {len(rows)} of {len(expected_keys)} rows"
        )
    if "HWEB27_TAG_GUARDS_OK" not in result.stdout:
        raise RuntimeError("private Go probe omitted exact tag lookahead checks")

    for state, root, event in expected_keys:
        expected = _expect_transition(state, event, root)
        if rows[(state, root, event)] != expected:
            raise RuntimeError(
                f"runtime/spec transition mismatch {(state, root, event)}: "
                f"{rows[(state, root, event)]!r} != {expected!r}"
            )
    return rows


def _to_node(state: str, root: str, event: str) -> str:
    if state == "NoRoot":
        return "NoRoot"
    if event == "StartUL":
        root = "ul"
    elif event == "StartOL":
        root = "ol"
    return f"{state}:{root}"


def _relation(
    observed: dict[tuple[str, str, str], Transition],
) -> dict[tuple[str, str], Transition]:
    result: dict[tuple[str, str], Transition] = {}
    for node in NODES:
        if node == "NoRoot":
            state, root = "NoRoot", ""
        else:
            state, root = node.split(":", maxsplit=1)
        for event in EVENTS:
            row = observed[(state, root, event)]
            next_node = _to_node(row.next_state, root, event)
            result[(node, event)] = Transition(next_node, row.error_kind, row.accepted)
    return result


def _model(
    relation: dict[tuple[str, str], Transition],
    trace: tuple[str, ...],
    *,
    mutant: str | None = None,
) -> str:
    table = dict(relation)
    overrides: dict[tuple[str, str], Transition] = {}
    if mutant == "allow-empty-list":
        overrides[("BeforeItem:ul", "EndUL")] = Transition("Closed:ul", "", True)
        overrides[("BeforeItem:ol", "EndOL")] = Transition("Closed:ol", "", True)
    elif mutant == "allow-mismatched-end":
        for phase in ("BeforeItem", "InItem", "BetweenItems"):
            overrides[(f"{phase}:ul", "EndOL")] = Transition("Closed:ul", "", True)
            overrides[(f"{phase}:ol", "EndUL")] = Transition("Closed:ol", "", True)
    elif mutant == "allow-open-eof":
        overrides[("InItem:ul", "EOF")] = Transition("Closed:ul", "", True)
        overrides[("InItem:ol", "EOF")] = Transition("Closed:ol", "", True)
    elif mutant == "allow-orphan-item-end":
        overrides[("NoRoot", "EndLI")] = Transition("NoRoot", "", True)
    elif mutant == "allow-second-root":
        overrides[("Closed:ul", "StartOL")] = Transition("BeforeItem:ol", "", True)
        overrides[("Closed:ol", "StartUL")] = Transition("BeforeItem:ul", "", True)
    elif mutant is not None:
        raise ValueError(f"unknown mutation: {mutant}")
    table.update(overrides)

    formula = CNF()
    state_rows = [
        {node: formula.var() for node in NODES} for _ in range(len(trace) + 1)
    ]
    event_rows = [{event: formula.var() for event in EVENTS} for _ in trace]
    for row in state_rows:
        formula.clause(*row.values())
        for index, left in enumerate(row.values()):
            for right in list(row.values())[index + 1 :]:
                formula.clause(-left, -right)
    for row in event_rows:
        formula.clause(*row.values())
        for index, left in enumerate(row.values()):
            for right in list(row.values())[index + 1 :]:
                formula.clause(-left, -right)
    formula.clause(state_rows[0]["NoRoot"])
    for slot, event in enumerate(trace):
        if event not in EVENTS:
            raise ValueError(f"unknown trace event: {event}")
        formula.clause(event_rows[slot][event])
        if event == "EOF" and slot != len(trace) - 1:
            raise ValueError("EOF must be final")
        for node in NODES:
            for chosen_event in EVENTS:
                row = table[(node, chosen_event)]
                if row.accepted:
                    formula.clause(
                        -state_rows[slot][node],
                        -event_rows[slot][chosen_event],
                        state_rows[slot + 1][row.next_state],
                    )
                else:
                    formula.clause(
                        -state_rows[slot][node], -event_rows[slot][chosen_event]
                    )
    formula.clause(state_rows[-1]["Closed:ul"], state_rows[-1]["Closed:ol"])
    return formula.dimacs()


def _solve(dimacs: str) -> str:
    result = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "."],
        cwd=BRIDGE,
        input=dimacs,
        text=True,
        capture_output=True,
        check=False,
        timeout=90,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    if result.returncode != 0:
        raise RuntimeError(f"Go SAT bridge failed: {result.stderr.strip()}")
    return result.stdout.strip().upper()


def _check(label: str, actual: str, expected: str) -> None:
    if actual != expected:
        raise RuntimeError(f"{label}: solver returned {actual}, expected {expected}")


def _gate_truth_model(gate: str, *, mismatch: bool) -> str:
    model = CNF()
    for left_value in (False, True):
        for right_value in (False, True):
            left = model.var()
            right = model.var()
            out = model.var()
            if gate == "and":
                model.clause(-out, left)
                model.clause(-out, right)
                model.clause(out, -left, -right)
                expected = left_value and right_value
            elif gate == "or":
                model.clause(-left, out)
                model.clause(-right, out)
                model.clause(left, right, -out)
                expected = left_value or right_value
            elif gate == "xor":
                model.clause(-left, -right, -out)
                model.clause(left, right, -out)
                model.clause(left, -right, out)
                model.clause(-left, right, out)
                expected = left_value != right_value
            else:
                raise ValueError(f"unknown gate: {gate}")
            model.clause(left if left_value else -left)
            model.clause(right if right_value else -right)
            result = not expected if mismatch else expected
            model.clause(out if result else -out)
    return model.dimacs()


def _guard_model(width: int, query: str) -> str:
    model = CNF()
    max_int = (1 << 63) - 1
    values = tuple(range(9)) + tuple(max_int - delta for delta in reversed(range(9)))
    lengths = {value: model.var() for value in values}
    offsets = {value: model.var() for value in values}
    for variables in (lengths, offsets):
        model.clause(*variables.values())
        for index, left in enumerate(variables.values()):
            for right in list(variables.values())[index + 1 :]:
                model.clause(-left, -right)

    admitted_pairs: list[int] = []
    weak_pairs: list[int] = []
    overrun_pairs: list[int] = []
    overflow_pairs: list[int] = []
    for length in values:
        for offset_value in values:
            pair = model.and_gate(lengths[length], offsets[offset_value])
            enough_after_offset = (
                offset_value < length and width <= length - offset_value
            )
            if enough_after_offset:
                admitted_pairs.append(pair)
            if offset_value < length and width <= length:
                weak_pairs.append(pair)
            if offset_value + width > length:
                overrun_pairs.append(pair)
            if offset_value + width > max_int:
                overflow_pairs.append(pair)

    def any_of(literals: list[int]) -> int:
        return model.or_many(literals) if literals else model.constant(False)

    admitted = any_of(admitted_pairs)
    weakly_admitted = any_of(weak_pairs)
    overrun = any_of(overrun_pairs)
    overflow = any_of(overflow_pairs)

    if query == "legal_near_max":
        model.clause(lengths[max_int])
        model.clause(offsets[max_int - width])
        model.clause(admitted)
    elif query == "reject_near_max_truncation":
        model.clause(lengths[max_int])
        model.clause(offsets[max_int - width + 1])
        model.clause(admitted)
    elif query == "no_signed_overflow":
        model.clause(admitted)
        model.clause(overflow)
    elif query == "end_within_source":
        model.clause(admitted)
        model.clause(overrun)
    elif query == "length_only_mutant":
        model.clause(lengths[max_int])
        model.clause(offsets[max_int - width + 1])
        model.clause(weakly_admitted)
        model.clause(overflow)
    else:
        raise ValueError(f"unknown guard query: {query}")
    return model.dimacs()


def run() -> None:
    for gate in ("and", "or", "xor"):
        _check(
            f"{gate} gate expected truth table",
            _solve(_gate_truth_model(gate, mismatch=False)),
            "SAT",
        )
        _check(
            f"{gate} gate opposite truth table",
            _solve(_gate_truth_model(gate, mismatch=True)),
            "UNSAT",
        )
    observed = _source_probe()
    relation = _relation(observed)
    traces = (
        (
            "UL with omitted LI end at next LI and root end",
            ("StartUL", "StartLI", "StartLI", "EndUL", "EOF"),
            None,
            "SAT",
        ),
        (
            "OL with explicit LI end",
            ("StartOL", "StartLI", "EndLI", "EndOL", "EOF"),
            None,
            "SAT",
        ),
        ("empty UL rejected", ("StartUL", "EndUL", "EOF"), None, "UNSAT"),
        (
            "empty UL mutant witness",
            ("StartUL", "EndUL", "EOF"),
            "allow-empty-list",
            "SAT",
        ),
        (
            "wrong root kind rejected",
            ("StartUL", "StartLI", "EndOL", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "mismatched-end mutant witness",
            ("StartUL", "StartLI", "EndOL", "EOF"),
            "allow-mismatched-end",
            "SAT",
        ),
        (
            "open root at EOF rejected",
            ("StartOL", "StartLI", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "open-root EOF mutant witness",
            ("StartOL", "StartLI", "EOF"),
            "allow-open-eof",
            "SAT",
        ),
        (
            "orphan item end rejected",
            ("EndLI", "StartUL", "StartLI", "EndUL", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "orphan item end mutant witness",
            ("EndLI", "StartUL", "StartLI", "EndUL", "EOF"),
            "allow-orphan-item-end",
            "SAT",
        ),
        (
            "second root rejected",
            ("StartUL", "StartLI", "EndUL", "StartOL", "StartLI", "EndOL", "EOF"),
            None,
            "UNSAT",
        ),
        (
            "second root mutant witness",
            ("StartUL", "StartLI", "EndUL", "StartOL", "StartLI", "EndOL", "EOF"),
            "allow-second-root",
            "SAT",
        ),
        ("EOF without root rejected", ("EOF",), None, "UNSAT"),
    )
    for label, trace, mutant, expected in traces:
        actual = _solve(_model(relation, trace, mutant=mutant))
        _check(label, actual, expected)

    guard_expectations = (
        ("legal_near_max", "SAT"),
        ("reject_near_max_truncation", "UNSAT"),
        ("no_signed_overflow", "UNSAT"),
        ("end_within_source", "UNSAT"),
        ("length_only_mutant", "SAT"),
    )
    for width in (4, 5):
        for query, expected in guard_expectations:
            _check(
                f"lookahead width {width} {query}",
                _solve(_guard_model(width, query)),
                expected,
            )
    print(
        "HWEB27 source-probed Go transition rows passed: 63 reachable "
        "state/root/event contexts; 65,501 out-of-domain enum pairs rejected."
    )
    print(
        "Go CDCL bounded HWEB27 SAT passed: empty/mismatched/unclosed/duplicate "
        "list and orphan-item controls; finite width-4/5 guard domains include "
        "representable MaxInt offsets."
    )
    print(
        f"Runtime source SHA-256: {EXPECTED_RUNTIME_SHA256}. Public parser "
        "finite input replay is covered separately by native assurance."
    )


if __name__ == "__main__":
    run()
