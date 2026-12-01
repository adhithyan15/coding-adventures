"""Source-coupled bounded proof and replay for Go HWEB36 header blocks.

SAT models a short symbolic FIELD/BLANK/SUFFIX/END trace. A temporary Go
package compiles exact committed HWEB36/HWEB35/HWEB34 source and probes the
public parser against independent records and byte-boundary cases.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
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


class _GoIntCNF(CNF):
    """Bit-blasted arithmetic for nonnegative signed Go int magnitudes."""

    def _false(self) -> int:
        value = self.var()
        self.clause(value)
        return -value

    def and_gate(self, *inputs: int) -> int:
        output = self.var()
        for item in inputs:
            self.clause(-output, item)
        self.clause(output, *(-item for item in inputs))
        return output

    def or_gate(self, *inputs: int) -> int:
        output = self.var()
        for item in inputs:
            self.clause(-item, output)
        self.clause(-output, *inputs)
        return output

    def xor_gate(self, left: int, right: int) -> int:
        output = self.var()
        self.clause(-left, -right, -output)
        self.clause(left, right, -output)
        self.clause(left, -right, output)
        self.clause(-left, right, output)
        return output

    def add(self, left: list[int], right: list[int]) -> tuple[list[int], int]:
        carry = self._false()
        result: list[int] = []
        for a, b in zip(left, right):
            result.append(self.xor_gate(self.xor_gate(a, b), carry))
            next_carry = self.var()
            # Six-clause majority relation for carry-out.
            self.clause(-a, -b, next_carry)
            self.clause(-a, -carry, next_carry)
            self.clause(-b, -carry, next_carry)
            self.clause(a, b, -next_carry)
            self.clause(a, carry, -next_carry)
            self.clause(b, carry, -next_carry)
            carry = next_carry
        return result, carry

    def add_two(self, bits: list[int]) -> tuple[list[int], int]:
        result = [bits[0]]
        inverted = self.var()
        self.clause(-inverted, -bits[1])
        self.clause(inverted, bits[1])
        result.append(inverted)
        carry = bits[1]
        for bit in bits[2:]:
            result.append(self.xor_gate(bit, carry))
            carry = self.and_gate(bit, carry)
        return result, carry

    def subtract_two(self, bits: list[int]) -> tuple[list[int], int]:
        """Return low bits and borrow/sign bit of signed `bits - 2`."""
        result = [bits[0]]
        inverted = self.var()
        self.clause(-inverted, -bits[1])
        self.clause(inverted, bits[1])
        result.append(inverted)
        borrow = -bits[1]
        for bit in bits[2:]:
            result.append(self.xor_gate(bit, borrow))
            borrow = self.and_gate(borrow, -bit)
        return result, borrow

    def less_than(self, left: list[int], right: list[int]) -> int:
        """Unsigned comparison from the borrow bit of left - right."""
        borrow = self._false()
        for a, b in zip(left, right):
            # borrow-out is majority(~a, b, borrow).
            x, y, z = -a, b, borrow
            next_borrow = self.var()
            self.clause(-x, -y, next_borrow)
            self.clause(-x, -z, next_borrow)
            self.clause(-y, -z, next_borrow)
            self.clause(x, y, -next_borrow)
            self.clause(x, z, -next_borrow)
            self.clause(y, z, -next_borrow)
            borrow = next_borrow
        return borrow

    def leq(self, left: list[int], right: list[int]) -> int:
        return -self.less_than(right, left)

    def pin(self, bits: list[int], value: int) -> None:
        if value < 0 or value >= 1 << len(bits):
            raise ValueError("constant outside bit-vector width")
        for index, bit in enumerate(bits):
            self.clause(bit if value >> index & 1 else -bit)


def _go_int_model(
    int_width: int,
    query: str,
    *,
    source_guard: bool = True,
    index_contract: bool = False,
) -> _GoIntCNF:
    """Model the source's signed-int cursor operations at Go int width.

    Cursor, remaining, and a successful Index offset are nonnegative signed
    ints; `relative_negative` represents the separate -1 search-miss class.
    """
    if int_width not in (32, 64):
        raise ValueError("Go int width must be 32 or 64 bits")
    width = int_width - 1  # sign bit is zero for nonnegative input domains
    maximum = (1 << width) - 1
    formula = _GoIntCNF()
    cursor = [formula.var() for _ in range(width)]
    remaining = [formula.var() for _ in range(width)]
    relative = [formula.var() for _ in range(width)]
    relative_negative = formula.var()

    # The slice invariant is encoded as an actual length vector, not merely an
    # assumption that the addition has no carry.
    length, length_carry = formula.add(cursor, remaining)
    formula.clause(-length_carry)

    guard_ok = None
    if source_guard:
        rem_minus_two, borrow = formula.subtract_two(remaining)
        guard_ok = formula.and_gate(
            -relative_negative, -borrow, formula.leq(relative, rem_minus_two)
        )
        formula.clause(guard_ok)

    if index_contract:
        # Successful bytes.Index means the exact two-byte match fits in the
        # suffix: relative >= 0 and relative+2 <= remaining.
        rel_plus_two, rel_carry = formula.add_two(relative)
        remaining_ge_two = formula.or_gate(*remaining[1:])
        index_ok = formula.and_gate(
            -relative_negative,
            -rel_carry,
            remaining_ge_two,
            formula.leq(rel_plus_two, remaining),
        )
        formula.clause(index_ok)
    elif not source_guard:
        # This is only used by the weakened-guard control with an impossible
        # successful Index result; it retains the nonnegative branch.
        formula.clause(-relative_negative)

    if query == "next_outside_slice_reduced":
        # `len = cursor + remaining` is the length output above; source code
        # advances `cursor + relative + 2`. With all checked additions
        # nonoverflowing, cancellation of their common cursor reduces the
        # counterexample exactly to relative+2 > remaining.
        rel_plus_two, rel_carry = formula.add_two(relative)
        wider = formula.less_than(remaining, rel_plus_two)
        formula.clause(formula.or_gate(rel_carry, wider))
        return formula

    line_end, first_carry = formula.add(cursor, relative)
    next_cursor, second_carry = formula.add_two(line_end)
    overflow = formula.or_gate(first_carry, second_carry)

    if query == "overflow":
        formula.clause(overflow)
    elif query == "line_end_before_cursor":
        formula.clause(-first_carry)
        line_before = formula.less_than(line_end, cursor)
        formula.clause(line_before)
    elif query == "next_not_progress":
        formula.clause(-first_carry)
        formula.clause(-second_carry)
        formula.clause(formula.leq(next_cursor, cursor))
    elif query == "max_boundary":
        formula.pin(cursor, maximum - 2)
        formula.pin(remaining, 2)
        formula.pin(relative, 0)
        formula.pin(length, maximum)
        formula.clause(-first_carry)
        formula.clause(-second_carry)
        formula.pin(next_cursor, maximum)
    elif query == "short_tail_accepted":
        formula.pin(cursor, maximum - 1)
        formula.pin(remaining, 1)
        formula.pin(relative, 0)
        if guard_ok is None:
            raise RuntimeError("source guard must be enabled for rejection control")
    elif query == "negative_relative_accepted":
        formula.clause(relative_negative)
        if guard_ok is None:
            raise RuntimeError("source guard must be enabled for negative control")
    elif query == "weakened_short_tail_overflow":
        if source_guard or index_contract:
            raise RuntimeError("mutant witness must relax guard and Index contract")
        formula.pin(cursor, maximum - 1)
        formula.pin(remaining, 1)
        formula.pin(relative, 0)
        formula.clause(overflow)
    else:
        raise ValueError(query)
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
    print(f"SAT {label} ...", flush=True)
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

    for width in (32, 64):
        arithmetic = (
            ("source guard blocks overflow", "overflow", "UNSAT", True, False),
            ("Index contract alone blocks overflow", "overflow", "UNSAT", False, True),
            (
                "next cursor beyond length (canceled common prefix)",
                "next_outside_slice_reduced",
                "UNSAT",
                True,
                False,
            ),
            (
                "line end does not precede cursor",
                "line_end_before_cursor",
                "UNSAT",
                True,
                False,
            ),
            ("next cursor makes progress", "next_not_progress", "UNSAT", True, False),
            ("exact MaxInt boundary", "max_boundary", "SAT", True, False),
            (
                "short-tail relative rejected",
                "short_tail_accepted",
                "UNSAT",
                True,
                False,
            ),
            (
                "negative relative rejected",
                "negative_relative_accepted",
                "UNSAT",
                True,
                False,
            ),
            (
                "weakened guard overflow witness",
                "weakened_short_tail_overflow",
                "SAT",
                False,
                False,
            ),
        )
        for label, query, expected, guard, index_contract in arithmetic:
            _expect(
                f"Go int{width} {label}",
                _go_int_model(
                    width, query, source_guard=guard, index_contract=index_contract
                ),
                expected,
            )

    print(f"Exact-source Go probe passed {replay_count} checks.")
    print(
        "Bounded symbolic trace model passed 10 structural queries plus 18 fixed-width signed Go-int queries at 32 and 64 bits."
    )
    print(
        "The model abstracts field-line validity and bounds traces to four slots. Arithmetic models nonnegative signed ints, the actual len=cursor+remaining output, exact remaining-2 guard, both cursor additions, cursor interval/progress, and a deliberately impossible Index mutant witness. With checked additions, the next-cursor <= length counterexample reduces by common-cursor cancellation to relative+2 > remaining; this is bounded arithmetic evidence, not arbitrary-length parser equivalence."
    )


if __name__ == "__main__":
    run()
