"""Source-coupled bounded proof and replay for Go HWEB37 response heads.

SAT composes already-validated STATUS and BLOCK atoms. An isolated same-
package Go test compiles the exact committed HWEB37/HWEB36/HWEB35/HWEB34
sources and checks public composition and byte boundaries.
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
    "http10_response_head.go": "fc3798c695a4400d8dfe9f9d18eede82059650eb1caf6e0bfa91e2ab606ecc32",
    "http10_header_block.go": "8220fe7e95fa6d5c95450ee7847027f0bcb0659eae3da49125167556a680d499",
    "http10_header_field_line.go": "eb433e855a563c66998680ae8d707f4b928b7b2aaa670b0cf951dcb83461f85e",
    "http10_status_line.go": "8f45680bafd78aa51568dd6045e3e18ebca7fcf26453308cd3b2e2aa2e480e35",
}
EVENTS = ("STATUS", "BLOCK", "SUFFIX", "END")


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

    def dimacs(self) -> str:
        lines = [f"p cnf {self.count} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _composition_model(
    *,
    require_status: bool = True,
    require_block: bool = True,
    allow_suffix: bool = False,
    allow_wrong_order: bool = False,
    length: int = 4,
) -> tuple[CNF, list[dict[str, int]]]:
    """Bounded abstract language STATUS BLOCK END*, with no suffix."""
    formula = CNF()
    slots = [{event: formula.var() for event in EVENTS} for _ in range(length)]
    for slot in slots:
        formula.clause(*(slot[event] for event in EVENTS))
        for index, left in enumerate(EVENTS):
            for right in EVENTS[index + 1 :]:
                formula.clause(-slot[left], -slot[right])

    for index in range(length - 1):
        for event in EVENTS[:-1]:
            formula.clause(-slots[index]["END"], -slots[index + 1][event])
        for later in range(index + 1, length):
            for event in ("STATUS", "BLOCK"):
                formula.clause(-slots[index][event], -slots[later][event])
            if not allow_wrong_order:
                formula.clause(-slots[index]["BLOCK"], -slots[later]["STATUS"])

    if not allow_suffix:
        for slot in slots:
            formula.clause(-slot["SUFFIX"])
    if require_status:
        formula.clause(*(slot["STATUS"] for slot in slots))
    if require_block:
        formula.clause(*(slot["BLOCK"] for slot in slots))
    return formula, slots


def _pin_source() -> dict[str, bytes]:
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
    return copied


def _source_probe() -> int:
    copied = _pin_source()
    test_source = r"""package historicalweb

import (
    "errors"
    "fmt"
    "reflect"
    "testing"
)

func TestHWEB37ExactSourceProbe(t *testing.T) {
    checks := 0
    valid := []struct {
        wire []byte
        want HTTP10ResponseHead
    }{
        {[]byte("HTTP/1.0 200 OK\r\n\r\n"), HTTP10ResponseHead{
            StatusLine: HTTP10StatusLine{StatusCode: 200, Reason: "OK"},
            Headers: []HTTP10HeaderFieldLine{},
        }},
        {append([]byte("HTTP/1.0 299 "), append([]byte{0xff, 0x80}, []byte("\r\n\r\n")...)...), HTTP10ResponseHead{
            StatusLine: HTTP10StatusLine{StatusCode: 299, Reason: string([]byte{0xff, 0x80})},
            Headers: []HTTP10HeaderFieldLine{},
        }},
        {[]byte("HTTP/1.0 204 No Content\r\nX:one\r\nx:two\r\nX:\xff\r\n\r\n"), HTTP10ResponseHead{
            StatusLine: HTTP10StatusLine{StatusCode: 204, Reason: "No Content"},
            Headers: []HTTP10HeaderFieldLine{{Name: "X", Value: "one"}, {Name: "x", Value: "two"}, {Name: "X", Value: string([]byte{0xff})}},
        }},
    }
    for _, example := range valid {
        got, err := ParseHTTP10ResponseHead(example.wire)
        if err != nil || !reflect.DeepEqual(got, example.want) { t.Fatalf("composition mismatch: %#v %v, want %#v", got, err, example.want) }
        if got.Headers == nil { t.Fatal("successful response requires an allocated headers slice") }
        split := -1
        for i := 0; i+1 < len(example.wire); i++ { if example.wire[i] == '\r' && example.wire[i+1] == '\n' { split = i+2; break } }
        if split < 0 { t.Fatal("valid example has no status CRLF") }
        status, statusErr := ParseHTTP10StatusLine(example.wire[:split])
        headers, headersErr := ParseHTTP10HeaderBlock(example.wire[split:])
        if statusErr != nil || headersErr != nil || status != got.StatusLine || !reflect.DeepEqual(headers, got.Headers) { t.Fatal("response head differs from exact component slices") }
        checks++
    }

    invalid := [][]byte{
        []byte(""), []byte("HTTP/1.0 200 OK"), []byte("HTTP/1.0 200 OK\r\n"),
        []byte("HTTP/1.0 200 OK\r\nX:one\r\n"), []byte("HTTP/1.0 099 Low\r\n\r\n"),
        []byte("HTTP/1.0 200 OK\n\r\n"), []byte("HTTP/1.0 200 OK\r\n\r\n\r\n"),
        []byte("HTTP/1.0 200 OK\r\n\r\nbody"), []byte("HTTP/1.0 200 OK\r\nX:one\r\n\r\nY:z\r\n"),
        []byte("HTTP/1.0 200 OK\r\nX:one\r\n bad\r\n\r\n"),
    }
    for _, wire := range invalid {
        got, err := ParseHTTP10ResponseHead(wire)
        if !errors.Is(err, ErrInvalidHTTP10ResponseHead) || !reflect.DeepEqual(got, HTTP10ResponseHead{}) { t.Fatalf("invalid head returned %#v, %v: %q", got, err, wire) }
        checks++
    }

    base := []byte("HTTP/1.0 200 OK\r\n\r\n")
    for octet := 0; octet < 256; octet++ {
        wire := append(append([]byte(nil), base...), byte(octet))
        got, err := ParseHTTP10ResponseHead(wire)
        if !errors.Is(err, ErrInvalidHTTP10ResponseHead) || !reflect.DeepEqual(got, HTTP10ResponseHead{}) { t.Fatalf("accepted response suffix 0x%02x", octet) }
        checks++
    }
    for cut := 0; cut < len(base); cut++ {
        got, err := ParseHTTP10ResponseHead(base[:cut])
        if !errors.Is(err, ErrInvalidHTTP10ResponseHead) || !reflect.DeepEqual(got, HTTP10ResponseHead{}) { t.Fatalf("accepted truncated head at %d", cut) }
        checks++
    }
    fmt.Printf("HWEB37_CHECKS %d\n", checks)
}
"""
    with tempfile.TemporaryDirectory(prefix="hweb37-response-head-") as directory:
        scratch = Path(directory)
        for filename, source in copied.items():
            (scratch / filename).write_bytes(source)
        (scratch / "go.mod").write_text(
            "module hweb37-response-head-probe\n\ngo 1.26\n"
        )
        (scratch / "source_probe_test.go").write_text(test_source)
        result = subprocess.run(
            [
                os.environ.get("HWEB_GO", "go"),
                "test",
                "-run",
                "^TestHWEB37ExactSourceProbe$",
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
        if line.startswith("HWEB37_CHECKS "):
            return int(line.removeprefix("HWEB37_CHECKS "))
    raise RuntimeError("exact source probe did not report a count")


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
        raise RuntimeError(f"{label}: got {actual}, expected {expected}")


def _status_split_boundary_model(*, overflow_case: bool, weakened: bool) -> CNF:
    """Finite exact-boundary miter for statusEnd <= len(wire)-2."""
    maximum = sys.maxsize
    cases = (
        (maximum, maximum - 2),  # end+2 == len == MAX
        (maximum, maximum - 1),  # end+2 == MAX+1, guard rejects
    )
    formula = CNF()
    choices = tuple(formula.var() for _ in cases)
    formula.clause(*choices)
    for index, left in enumerate(choices):
        for right in choices[index + 1 :]:
            formula.clause(-left, -right)
    formula.clause(choices[1 if overflow_case else 0])
    if not weakened:
        formula.clause(-choices[1])
    return formula


def run() -> None:
    replay_count = _source_probe()
    formula, slots = _composition_model()
    _expect("a complete status and block composition exists", formula, "SAT")
    formula, slots = _composition_model()
    for slot in slots:
        formula.clause(-slot["STATUS"])
    _expect("missing status-line component forbidden", formula, "UNSAT")
    formula, slots = _composition_model(require_status=False)
    for slot in slots:
        formula.clause(-slot["STATUS"])
    _expect("missing-status mutant witness", formula, "SAT")

    formula, slots = _composition_model()
    for slot in slots:
        formula.clause(-slot["BLOCK"])
    _expect("missing header-block component forbidden", formula, "UNSAT")
    formula, slots = _composition_model(require_block=False)
    for slot in slots:
        formula.clause(-slot["BLOCK"])
    _expect("missing-block mutant witness", formula, "SAT")

    formula, slots = _composition_model()
    formula.clause(slots[0]["BLOCK"])
    formula.clause(slots[1]["STATUS"])
    _expect("reversed components forbidden", formula, "UNSAT")
    formula, slots = _composition_model(allow_wrong_order=True)
    formula.clause(slots[0]["BLOCK"])
    formula.clause(slots[1]["STATUS"])
    _expect("reversed-order mutant witness", formula, "SAT")

    formula, slots = _composition_model()
    formula.clause(slots[2]["SUFFIX"])
    _expect("suffix after complete head forbidden", formula, "UNSAT")
    formula, slots = _composition_model(allow_suffix=True)
    formula.clause(slots[2]["SUFFIX"])
    _expect("suffix-accepting mutant witness", formula, "SAT")

    _expect(
        "MaxInt status split boundary",
        _status_split_boundary_model(overflow_case=False, weakened=False),
        "SAT",
    )
    _expect(
        "status width guard excludes MaxInt+1",
        _status_split_boundary_model(overflow_case=True, weakened=False),
        "UNSAT",
    )
    _expect(
        "weakened status width guard admits overflow witness",
        _status_split_boundary_model(overflow_case=True, weakened=True),
        "SAT",
    )

    print(f"Exact-source Go composition probe passed {replay_count} checks.")
    print(
        "Bounded composition SAT passed 9 structural queries and 3 finite MaxInt split-boundary queries with weakened controls."
    )
    print(
        "The model treats STATUS and BLOCK as already-validated atoms and uses four structural slots; component grammar is source-probed separately."
    )


if __name__ == "__main__":
    run()
