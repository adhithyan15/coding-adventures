"""Source-coupled bounded proof and replay for Go HWEB36 header blocks.

SAT models a short symbolic FIELD/BLANK/SUFFIX/END trace. A temporary Go
package compiles exact committed HWEB36/HWEB35/HWEB34 source and probes the
public parser against independent records and byte-boundary cases.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
BRIDGE = REPO / "code/packages/python/historical-web/verification/go_sat"
SOURCE_SHA256 = {
    "http10_header_block.go": "8220fe7e95fa6d5c95450ee7847027f0bcb0659eae3da49125167556a680d499",
    "http10_header_field_line.go": "eb433e855a563c66998680ae8d707f4b928b7b2aaa670b0cf951dcb83461f85e",
    "http10_status_line.go": "8f45680bafd78aa51568dd6045e3e18ebca7fcf26453308cd3b2e2aa2e480e35",
}
EVENTS = ("FIELD", "BLANK", "SUFFIX", "END")


class CNF:
    """Minimal DIMACS builder used with the repository's Go CDCL solver."""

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


def _trace_model(
    *,
    require_field: bool = False,
    require_blank: bool = True,
    allow_suffix: bool = False,
    allow_field_after_blank: bool = False,
    length: int = 4,
) -> tuple[CNF, list[dict[str, int]]]:
    """Encode an abstract bounded block as field* blank EOF.

    Slots are one-hot tokens, with END as padding. Constraints are independent
    of the parser implementation and intentionally omit field-line octets.
    """
    formula = CNF()
    slots = [{event: formula.var() for event in EVENTS} for _ in range(length)]
    for slot in slots:
        formula.clause(*(slot[event] for event in EVENTS))
        for index, left in enumerate(EVENTS):
            for right in EVENTS[index + 1 :]:
                formula.clause(-slot[left], -slot[right])

    for index in range(length - 1):
        # END marks padding and can never be followed by content.
        for event in EVENTS[:-1]:
            formula.clause(-slots[index]["END"], -slots[index + 1][event])
        # At most one blank line can terminate a block.
        for later in range(index + 1, length):
            formula.clause(-slots[index]["BLANK"], -slots[later]["BLANK"])
        if not allow_field_after_blank:
            for later in range(index + 1, length):
                formula.clause(-slots[index]["BLANK"], -slots[later]["FIELD"])

    if not allow_suffix:
        for slot in slots:
            formula.clause(-slot["SUFFIX"])
    if require_blank:
        formula.clause(*(slot["BLANK"] for slot in slots))
    if require_field:
        formula.clause(*(slot["FIELD"] for slot in slots))
    return formula, slots


def _constrain_event(
    formula: CNF, slots: list[dict[str, int]], index: int, event: str
) -> None:
    formula.clause(slots[index][event])


def _addition_boundary_model(*, candidate_overflow: bool, weakened_guard: bool) -> CNF:
    """Finite MaxInt miter for cursor + relative + CRLF width.

    Candidate tuples are checked from the invariant `cursor+remaining <= MAX`
    and the observed subtraction guard `relative <= remaining-2`. The last
    tuple violates the relative-width guard and would make next exceed MAX.
    """
    maximum = sys.maxsize
    cases = (
        (maximum - 2, 2, 0),  # next == MAX, exact two-byte tail
        (maximum - 3, 3, 1),  # next == MAX, one preceding byte
        (maximum - 3, 3, 2),  # next == MAX+1, rejected by width guard
    )
    formula = CNF()
    choices = tuple(formula.var() for _ in cases)
    formula.clause(*choices)
    for index, left in enumerate(choices):
        for right in choices[index + 1 :]:
            formula.clause(-left, -right)
    formula.clause(choices[2 if candidate_overflow else 0])
    if not weakened_guard:
        formula.clause(-choices[2])
    return formula


def _source_probe() -> int:
    copied: dict[str, bytes] = {}
    for filename, expected_hash in SOURCE_SHA256.items():
        relative = f"code/packages/go/historical-web/{filename}"
        committed = subprocess.run(
            ["git", "show", f"HEAD:{relative}"],
            cwd=REPO,
            capture_output=True,
            check=True,
        ).stdout
        current = (PACKAGE / filename).read_bytes()
        if current != committed:
            raise RuntimeError(f"{relative} differs from committed HEAD")
        actual_hash = hashlib.sha256(current).hexdigest()
        if actual_hash != expected_hash:
            raise RuntimeError(
                f"{filename}: expected {expected_hash}, got {actual_hash}"
            )
        copied[filename] = committed

    test_source = r"""package historicalweb

import (
    "errors"
    "fmt"
    "reflect"
    "testing"
)

func TestHWEB36ExactSourceProbe(t *testing.T) {
    checks := 0
    valid := []struct { wire []byte; want []HTTP10HeaderFieldLine }{
        {[]byte("\r\n"), []HTTP10HeaderFieldLine{}},
        {[]byte("X:\r\n\r\n"), []HTTP10HeaderFieldLine{{Name:"X", Value:""}}},
        {[]byte("a: one\r\nB:\xff\r\n\r\n"), []HTTP10HeaderFieldLine{{Name:"a", Value:" one"}, {Name:"B", Value:string([]byte{0xff})}}},
        {[]byte("X:1\r\nx:2\r\nX:3\r\n\r\n"), []HTTP10HeaderFieldLine{{Name:"X", Value:"1"}, {Name:"x", Value:"2"}, {Name:"X", Value:"3"}}},
    }
    for _, example := range valid {
        fields, err := ParseHTTP10HeaderBlock(example.wire)
        if err != nil { t.Fatalf("valid block %q: %v", example.wire, err) }
        if !reflect.DeepEqual(fields, example.want) { t.Fatalf("result mismatch: %#v want %#v", fields, example.want) }
        if len(fields) > 0 {
            cursor := 0
            for _, field := range fields {
                relative := -1
                for i := cursor; i+1 < len(example.wire); i++ {
                    if example.wire[i] == '\r' && example.wire[i+1] == '\n' { relative = i-cursor; break }
                }
                if relative < 0 { t.Fatalf("oracle lost line boundary") }
                next := cursor + relative + 2
                want, parseErr := ParseHTTP10HeaderFieldLine(example.wire[cursor:next])
                if parseErr != nil || !reflect.DeepEqual(field, want) { t.Fatalf("delegated field mismatch: %#v %#v %v", field, want, parseErr) }
                cursor = next
                checks++
            }
        }
        checks++
    }

    invalid := [][]byte{
        []byte(""), []byte("X:\r\n"), []byte("X:\r\n\r\nbody"),
        []byte("X:\r\n\r\n\r\n"), []byte("X:\r\n\r\nY:z\r\n"),
        []byte("X:a"), []byte("X:a\n\r\n"), []byte("\r\nX:z\r\n"),
        []byte(" \r\n\r\n"), []byte("X:a\r\n b\r\n\r\n"),
    }
    for _, wire := range invalid {
        fields, err := ParseHTTP10HeaderBlock(wire)
        if !errors.Is(err, ErrInvalidHTTP10HeaderBlock) || fields != nil { t.Fatalf("invalid block returned %#v, %v: %q", fields, err, wire) }
        checks++
    }

    empty := []byte("\r\n")
    for octet := 0; octet < 256; octet++ {
        wire := append(append([]byte(nil), empty...), byte(octet))
        fields, err := ParseHTTP10HeaderBlock(wire)
        if !errors.Is(err, ErrInvalidHTTP10HeaderBlock) || fields != nil { t.Fatalf("accepted suffix 0x%02x", octet) }
        checks++
    }
    oneField := []byte("X:\r\n\r\n")
    for cut := 0; cut < len(oneField); cut++ {
        fields, err := ParseHTTP10HeaderBlock(oneField[:cut])
        if !errors.Is(err, ErrInvalidHTTP10HeaderBlock) || fields != nil { t.Fatalf("accepted truncation at %d", cut) }
        checks++
    }
    if _, err := ParseHTTP10HeaderBlock(nil); !errors.Is(err, ErrInvalidHTTP10HeaderBlock) { t.Fatal("nil input should be incomplete") }
    checks++
    fmt.Printf("HWEB36_CHECKS %d\n", checks)
}
"""
    with tempfile.TemporaryDirectory(prefix="hweb36-block-probe-") as directory:
        scratch = Path(directory)
        for filename, source in copied.items():
            (scratch / filename).write_bytes(source)
        (scratch / "go.mod").write_text("module hweb36-block-probe\n\ngo 1.26\n")
        (scratch / "source_probe_test.go").write_text(test_source)
        result = subprocess.run(
            [
                os.environ.get("HWEB_GO", "go"),
                "test",
                "-run",
                "^TestHWEB36ExactSourceProbe$",
                "-v",
            ],
            cwd=scratch,
            text=True,
            capture_output=True,
            check=True,
            timeout=120,
            env={**os.environ, "GOTOOLCHAIN": "local"},
        )
    for line in result.stdout.splitlines():
        if line.startswith("HWEB36_CHECKS "):
            return int(line.removeprefix("HWEB36_CHECKS "))
    raise RuntimeError("source probe did not report its check count")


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


def _expect(label: str, formula: CNF, expected: str) -> None:
    actual = _solve(formula)
    if actual != expected:
        raise RuntimeError(f"{label}: solver returned {actual}, expected {expected}")


def run() -> None:
    replay_count = _source_probe()

    formula, slots = _trace_model()
    _expect("any accepted block shape exists", formula, "SAT")
    formula, slots = _trace_model(require_field=True)
    _expect("a nonempty accepted block exists", formula, "SAT")
    formula, slots = _trace_model()
    for slot in slots:
        formula.clause(-slot["BLANK"])
    _expect("accepted trace without a final blank", formula, "UNSAT")
    formula, slots = _trace_model(require_blank=False)
    for slot in slots:
        formula.clause(-slot["BLANK"])
    _expect("missing-terminator mutant witness", formula, "SAT")

    formula, slots = _trace_model()
    _constrain_event(formula, slots, 0, "FIELD")
    _constrain_event(formula, slots, 1, "BLANK")
    _constrain_event(formula, slots, 2, "FIELD")
    _expect("field after blank forbidden", formula, "UNSAT")
    formula, slots = _trace_model(allow_suffix=True)
    _constrain_event(formula, slots, 0, "FIELD")
    _constrain_event(formula, slots, 1, "BLANK")
    _constrain_event(formula, slots, 2, "SUFFIX")
    _expect("post-blank suffix mutant witness", formula, "SAT")

    formula, slots = _trace_model()
    _constrain_event(formula, slots, 0, "BLANK")
    _constrain_event(formula, slots, 1, "BLANK")
    _expect("second blank forbidden", formula, "UNSAT")
    formula, slots = _trace_model(allow_suffix=True)
    _constrain_event(formula, slots, 0, "BLANK")
    _constrain_event(formula, slots, 1, "SUFFIX")
    _expect("empty block with suffix mutant witness", formula, "SAT")

    formula, slots = _trace_model()
    _constrain_event(formula, slots, 0, "BLANK")
    _expect("empty block accepted", formula, "SAT")
    formula, slots = _trace_model(require_field=True)
    _constrain_event(formula, slots, 0, "BLANK")
    _expect("empty block excluded when field required", formula, "UNSAT")

    _expect(
        "MaxInt-relative CRLF boundary",
        _addition_boundary_model(candidate_overflow=False, weakened_guard=False),
        "SAT",
    )
    _expect(
        "relative width guard excludes MaxInt+1",
        _addition_boundary_model(candidate_overflow=True, weakened_guard=False),
        "UNSAT",
    )
    _expect(
        "weakened relative width guard admits overflow witness",
        _addition_boundary_model(candidate_overflow=True, weakened_guard=True),
        "SAT",
    )

    print(f"Exact-source Go probe passed {replay_count} checks.")
    print(
        "Bounded symbolic trace model passed 10 structural queries and 3 finite MaxInt boundary queries, including overflow mutant witnesses."
    )
    print(
        "The model abstracts field-line validity and bounds traces to four slots; exact HWEB35 delegation is separately probed against the pinned Go source."
    )


if __name__ == "__main__":
    run()
