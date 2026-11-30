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
import types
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


def _pin_h36_arithmetic() -> type:
    relative = (
        "code/packages/go/historical-web/verification/sat_http10_go_header_block.py"
    )
    committed = subprocess.run(
        ["git", "show", f"HEAD:{relative}"],
        cwd=REPO,
        capture_output=True,
        check=True,
    ).stdout
    current = (PACKAGE / "verification/sat_http10_go_header_block.py").read_bytes()
    if current != committed:
        raise RuntimeError(f"{relative} differs from committed HEAD")
    digest = hashlib.sha256(current).hexdigest()
    expected = "e9488813a838057a201371700356e0cabf8ed1a0f0221afd0c785bc41898453d"
    if digest != expected:
        raise RuntimeError(f"H36 arithmetic helper SHA mismatch: {digest}")
    helper_path = PACKAGE / "verification/sat_http10_go_header_block.py"
    module = types.ModuleType("hweb36_checked_go_int")
    module.__file__ = str(helper_path)
    sys.modules[module.__name__] = module
    exec(compile(current, str(helper_path), "exec"), module.__dict__)  # noqa: S102 - source bytes were authenticated above
    return module._GoIntCNF


def _status_split_arithmetic_model(int_width: int, case: str, cnf_type: type) -> CNF:
    """Bit-blast Go int statusEnd/len relations using the pinned H36 gates."""
    if int_width not in (32, 64):
        raise ValueError("Go int width must be 32 or 64 bits")
    width = int_width - 1
    maximum = (1 << width) - 1
    formula = cnf_type()
    length = [formula.var() for _ in range(width)]
    status_end = [formula.var() for _ in range(width)]
    index_is_negative = formula.var()  # bytes.Index miss is represented by -1.
    len_minus_two, borrow = formula.subtract_two(length)
    source_guard = formula.and_gate(
        -index_is_negative, -borrow, formula.leq(status_end, len_minus_two)
    )
    split_end, addition_carry = formula.add_two(status_end)

    if case == "guard_blocks_overflow_any_length":
        formula.clause(source_guard)
        end_past_length = formula.less_than(length, split_end)
        formula.clause(formula.or_gate(addition_carry, end_past_length))
    elif case == "exact_max_boundary":
        formula.pin(length, maximum)
        formula.pin(status_end, maximum - 2)
        formula.clause(source_guard)
        formula.clause(-addition_carry)
        formula.pin(split_end, maximum)
    elif case == "guard_rejects_overflowing_offset":
        formula.clause(-index_is_negative)
        formula.pin(length, maximum)
        formula.pin(status_end, maximum - 1)
        formula.clause(source_guard)
    elif case == "weakened_guard_overflow_witness":
        formula.clause(-index_is_negative)
        formula.pin(length, maximum)
        formula.pin(status_end, maximum - 1)
        formula.clause(addition_carry)
    elif case == "index_fit_implies_source_guard":
        formula.clause(-index_is_negative)
        formula.clause(-addition_carry)
        formula.clause(formula.leq(split_end, length))
        formula.clause(-source_guard)
    elif case == "negative_search_miss_rejected":
        formula.pin(length, 2)
        formula.clause(index_is_negative)
        formula.clause(source_guard)
    elif case == "weakened_negative_check_witness":
        formula.pin(length, 2)
        formula.clause(index_is_negative)
        weakened_guard = formula.and_gate(
            -borrow, formula.leq(status_end, len_minus_two)
        )
        formula.clause(weakened_guard)
    else:
        raise ValueError(case)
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

    int_cnf = _pin_h36_arithmetic()
    arithmetic_queries = (
        (
            "source guard excludes carry or end beyond length for all lengths",
            "guard_blocks_overflow_any_length",
            "UNSAT",
        ),
        ("exact statusEnd+2 equals MaxInt", "exact_max_boundary", "SAT"),
        (
            "source guard rejects synthetic MaxInt overflow offset",
            "guard_rejects_overflowing_offset",
            "UNSAT",
        ),
        (
            "weakened subtraction guard overflow witness",
            "weakened_guard_overflow_witness",
            "SAT",
        ),
        (
            "successful two-byte Index fit implies source guard",
            "index_fit_implies_source_guard",
            "UNSAT",
        ),
        ("negative Index miss rejected", "negative_search_miss_rejected", "UNSAT"),
        (
            "weakened negative-miss check witness",
            "weakened_negative_check_witness",
            "SAT",
        ),
    )
    for width in (32, 64):
        for label, query, expected in arithmetic_queries:
            _expect(
                f"Go int{width} {label}",
                _status_split_arithmetic_model(width, query, int_cnf),
                expected,
            )

    print(f"Exact-source Go composition probe passed {replay_count} checks.")
    print(
        "Bounded SAT passed 9 structural composition queries and 14 checked-int arithmetic queries (7 each at 32 and 64 bits)."
    )
    print(
        "The model treats STATUS and BLOCK as already-validated atoms and uses four structural slots; component grammar is source-probed separately."
    )


if __name__ == "__main__":
    run()
