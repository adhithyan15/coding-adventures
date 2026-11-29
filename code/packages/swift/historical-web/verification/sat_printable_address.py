"""Bounded SAT checks for HWEB19's HTTP/0.9 printable address guard.

This authenticates the Swift `[UInt8]` source guard, then compares the resulting
unsigned octet interval with an independent exact-value classifier. It proves
only per-octet address admission; it does not model framing or parsing.
"""

from __future__ import annotations

import os
import re
import subprocess
import tempfile
from pathlib import Path

LOW, HIGH = 0x21, 0x7E


class CNF:
    """Small Tseitin encoder; literals are signed DIMACS integers."""

    def __init__(self) -> None:
        self.next_var = 1
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        result = self.next_var
        self.next_var += 1
        return result

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def and_gate(self, left: int, right: int) -> int:
        output = self.var()
        self.clause(-output, left)
        self.clause(-output, right)
        self.clause(output, -left, -right)
        return output

    def or_gate(self, left: int, right: int) -> int:
        output = self.var()
        self.clause(-left, output)
        self.clause(-right, output)
        self.clause(left, right, -output)
        return output

    def xor_gate(self, left: int, right: int) -> int:
        output = self.var()
        self.clause(left, right, -output)
        self.clause(-left, -right, -output)
        self.clause(left, -right, output)
        self.clause(-left, right, output)
        return output

    def add_bits(self, left: list[int], right: list[int], carry: int) -> list[int]:
        result: list[int] = []
        for a, b in zip(left, right, strict=True):
            ab = self.xor_gate(a, b)
            result.append(self.xor_gate(ab, carry))
            carry = self.or_gate(self.and_gate(a, b), self.and_gate(ab, carry))
        return result

    def le_bits(self, left: list[int], right: list[int]) -> int:
        """Unsigned vector <= via MSB-first equal/less recurrence."""
        equal = self.var()
        self.clause(equal)
        less = self.var()
        self.clause(-less)
        for a, b in zip(reversed(left), reversed(right), strict=True):
            less = self.or_gate(less, self.and_many([equal, -a, b]))
            equal = self.and_gate(equal, -self.xor_gate(a, b))
        return self.or_gate(less, equal)

    def signed_le_bits(self, left: list[int], right: list[int]) -> int:
        """Two's-complement signed <=; vectors have the same width."""
        left_negative, right_negative = left[-1], right[-1]
        same_sign = -self.xor_gate(left_negative, right_negative)
        unsigned_le = self.le_bits(left, right)
        return self.or_gate(
            self.and_gate(left_negative, -right_negative),
            self.and_gate(same_sign, unsigned_le),
        )

    def and_many(self, values: list[int]) -> int:
        result = values[0]
        for value in values[1:]:
            result = self.and_gate(result, value)
        return result

    def or_many(self, values: list[int]) -> int:
        result = values[0]
        for value in values[1:]:
            result = self.or_gate(result, value)
        return result

    def ge_constant(self, bits: list[int], constant: int) -> int:
        equal = self.var()
        self.clause(equal)
        greater = self.var()
        self.clause(-greater)
        for index in reversed(range(len(bits))):
            bit = bits[index]
            if (constant >> index) & 1:
                equal = self.and_gate(equal, bit)
            else:
                greater = self.or_gate(greater, self.and_gate(equal, bit))
                equal = self.and_gate(equal, -bit)
        return self.or_gate(greater, equal)

    def le_constant(self, bits: list[int], constant: int) -> int:
        return -self.ge_constant(bits, constant + 1)

    def exact_accepted_set(self, bits: list[int], low: int, high: int) -> int:
        exact_values = [
            self.and_many(
                [
                    bit if (value >> index) & 1 else -bit
                    for index, bit in enumerate(bits)
                ]
            )
            for value in range(low, high + 1)
        ]
        return self.or_many(exact_values)

    def dimacs(self) -> str:
        lines = [f"p cnf {self.next_var - 1} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def source_bounds() -> tuple[int, int]:
    source = (
        Path(__file__).resolve().parents[1]
        / "Sources/HistoricalWeb/HistoricalWeb.swift"
    )
    text = source.read_text(encoding="utf-8")
    match = re.search(
        r"public\s+func\s+encodeHttp09Request\s*\(\s*_\s+address\s*:\s*\[\s*UInt8\s*\]\s*\).*?"
        r"address\.firstIndex\s*\(\s*where\s*:\s*\{\s*\$0\s*<\s*"
        r"(0x[0-9a-fA-F]+)\s*\|\|\s*\$0\s*>\s*(0x[0-9a-fA-F]+)\s*\}\s*\)",
        text,
        re.DOTALL,
    )
    if match is None:
        raise SystemExit(
            "Swift [UInt8] address guard drifted from authenticated source shape"
        )
    bounds = tuple(int(value, 16) for value in match.groups())
    if bounds != (LOW, HIGH):
        raise SystemExit(
            f"expected printable ASCII bounds {LOW:#04x}..{HIGH:#04x}, found {bounds!r}"
        )
    return bounds


def authenticate_scanner_span() -> None:
    """Require the indexed scanner's pre-slice remaining-span check."""
    source = (
        Path(__file__).resolve().parents[1]
        / "Sources/HistoricalWeb/HistoricalWeb.swift"
    )
    text = source.read_text(encoding="utf-8")
    required = re.compile(
        r"func\s+has\s*\(_\s*i\s*:\s*Int\s*,\s*_\s*pattern\s*:\s*\[Unicode\.Scalar\]\)"
        r"\s*->\s*Bool\s*\{.*?guard\s+i\s*>=\s*0\s*&&\s*i\s*<=\s*source\.count"
        r"\s*else\s*\{\s*return\s+false\s*\}\s*let\s+remaining\s*=\s*source\.count\s*-\s*i"
        r"\s*guard\s+pattern\.count\s*<=\s*remaining\s*else\s*\{\s*return\s+false\s*\}"
        r"\s*return\s+source\[i\.\.<\(i\s*\+\s*pattern\.count\)\]\.elementsEqual\(pattern\)",
        re.DOTALL,
    )
    if required.search(text) is None:
        raise SystemExit(
            "Swift indexed scanner span guard drifted from authenticated source shape"
        )


def scanner_miter(query: str, width: int = 32) -> str:
    """Model signed indexes with a width+1 independent nonwrapping sum."""
    model = CNF()
    index, count, length = ([model.var() for _ in range(width)] for _ in range(3))
    # Swift String scalar counts and pattern counts are nonnegative Ints.
    model.clause(-count[-1])
    model.clause(-length[-1])
    index_nonnegative = -index[-1]
    signed_index_le_count = model.signed_le_bits(index, count)
    valid_index = model.and_gate(index_nonnegative, signed_index_le_count)
    # `count - index` in two's complement. `valid_index` guarantees the result
    # is in 0...Int.max before the source checks pattern.count against it.
    one = model.var()
    model.clause(one)
    remaining = model.add_bits(count, [-bit for bit in index], one)
    source_span = model.and_gate(valid_index, model.le_bits(length, remaining))
    # Widen both nonnegative operands before adding: width+1 bits model the
    # exact mathematical sum even when the signed input range would overflow.
    zero = model.var()
    model.clause(zero)
    index_wide, length_wide = index + [-zero], length + [-zero]
    count_wide = count + [-zero]
    span_end = model.add_bits(index_wide, length_wide, -one)
    canonical_span = model.and_gate(valid_index, model.le_bits(span_end, count_wide))
    if query == "legal_span":
        model.clause(source_span)
    elif query == "span_mismatch":
        model.clause(-source_span, -canonical_span)
        model.clause(source_span, canonical_span)
    elif query == "span_guard_removed":
        # Keep the index-in-buffer condition but omit the length guard; force
        # the first element just beyond an empty remaining span.
        model.clause(valid_index)
        model.clause(-canonical_span)
        for vector, value in ((index, 0), (count, 0), (length, 1)):
            model.clause(
                *(bit if (value >> n) & 1 else -bit for n, bit in enumerate(vector))
            )
    elif query == "negative_index_guard_removed":
        # Without the `i >= 0` conjunct, signed `i <= count` and the remaining
        # length check admit i=-1, count=0, length=0 before an invalid slice.
        without_nonnegative = model.and_gate(
            signed_index_le_count, model.le_bits(length, remaining)
        )
        model.clause(without_nonnegative)
        model.clause(index[-1])
        for vector, value in ((count, 0), (length, 0)):
            model.clause(
                *(bit if (value >> n) & 1 else -bit for n, bit in enumerate(vector))
            )
    else:
        raise ValueError(f"unknown scanner SAT query: {query}")
    return model.dimacs()


def miter(query: str, low: int, high: int) -> str:
    model = CNF()
    bits = [model.var() for _ in range(8)]
    source_accept = model.and_gate(
        model.ge_constant(bits, low), model.le_constant(bits, high)
    )
    if query == "legal":
        model.clause(source_accept)
    elif query == "mismatch":
        independent = model.exact_accepted_set(bits, low, high)
        model.clause(-source_accept, -independent)
        model.clause(source_accept, independent)
    elif query in {"lower_guard_removed", "upper_guard_removed"}:
        value = low - 1 if query == "lower_guard_removed" else high + 1
        model.clause(
            model.le_constant(bits, high)
            if query == "lower_guard_removed"
            else model.ge_constant(bits, low)
        )
        model.clause(
            *(bit if (value >> index) & 1 else -bit for index, bit in enumerate(bits))
        )
    else:
        raise ValueError(f"unknown SAT query: {query}")
    return model.dimacs()


def solve(cnf: str, timeout_seconds: int = 90) -> str:
    root = Path(__file__).resolve().parents[5]
    bridge = root / "code/packages/python/historical-web/verification/go_sat"
    go = os.environ.get("HWEB_GO", "go")
    if len(cnf) <= 64 * 1024:
        runner, cwd = [go, "run", "."], bridge
    else:
        # The shared bridge intentionally caps DIMACS at 64 KiB. For these
        # bounded bit-vector miters, use a temporary wrapper around the exact
        # same repo solver with only that transport ceiling raised.
        with tempfile.TemporaryDirectory(prefix="hweb19-sat-large-") as temporary:
            work = Path(temporary)
            solver_module = root / "code/packages/go/sat-solver"
            (work / "go.mod").write_text(
                "module hweb19-sat-large\n\ngo 1.26\n\n"
                "require github.com/adhithyan15/coding-adventures/code/packages/go/sat-solver v0.0.0\n\n"
                f"replace github.com/adhithyan15/coding-adventures/code/packages/go/sat-solver => {solver_module}\n",
                encoding="utf-8",
            )
            (work / "main.go").write_text(LARGE_BRIDGE, encoding="utf-8")
            result = subprocess.run(
                [go, "run", "."],
                cwd=work,
                input=cnf,
                text=True,
                capture_output=True,
                check=True,
                timeout=timeout_seconds,
            )
            return result.stdout.strip().upper()
    result = subprocess.run(
        runner,
        cwd=cwd,
        input=cnf,
        text=True,
        capture_output=True,
        check=True,
        timeout=timeout_seconds,
    )
    return result.stdout.strip().upper()


LARGE_BRIDGE = r"""package main
import (
  "fmt"
  "io"
  "os"
  satsolver "github.com/adhithyan15/coding-adventures/code/packages/go/sat-solver"
)
func main() {
  const maxInput = 256 * 1024
  data, err := io.ReadAll(io.LimitReader(os.Stdin, maxInput+1)); fatal(err)
  if len(data) > maxInput { fatal(fmt.Errorf("DIMACS input exceeds %d-byte limit", maxInput)) }
  formula, err := satsolver.ParseDimacs(string(data)); fatal(err)
  solver, err := satsolver.NewSolver(); fatal(err)
  for i := uint32(0); i < formula.NumVars; i++ { _, err = solver.NewVar(); fatal(err) }
  for _, clause := range formula.Clauses { _, err = solver.AddClause(clause); fatal(err) }
  result, err := solver.Solve(); fatal(err)
  fmt.Println(result)
}
func fatal(err error) { if err != nil { fmt.Fprintln(os.Stderr, err); os.Exit(1) } }
"""


def main() -> None:
    authenticate_scanner_span()
    low, high = source_bounds()
    queries = ("legal", "mismatch", "lower_guard_removed", "upper_guard_removed")
    actual = tuple(solve(miter(query, low, high)) for query in queries)
    expected = ("SAT", "UNSAT", "SAT", "SAT")
    if actual != expected:
        raise SystemExit(
            f"expected {expected}, got {actual} for {low:#04x}..{high:#04x}"
        )
    print(f"Swift [UInt8] printable guard {low:#04x}..{high:#04x}: legal octet SAT")
    print("source interval vs independent exact-octet classifier: UNSAT mismatch")
    print(f"lower-bound mutant admits {low - 1:#04x}: SAT")
    print(f"upper-bound mutant admits {high + 1:#04x}: SAT")

    scanner_queries = (
        "legal_span",
        "span_mismatch",
        "span_guard_removed",
        "negative_index_guard_removed",
    )
    try:
        scanner_results = []
        for query in scanner_queries:
            print(f"scanner miter width=16 query={query} (timeout=45s)", flush=True)
            scanner_results.append(
                solve(scanner_miter(query, width=16), timeout_seconds=45)
            )
        scanner_actual = tuple(scanner_results)
    except subprocess.TimeoutExpired as error:
        raise SystemExit(
            f"16-bit scanner SAT query exceeded 45 seconds: {error}"
        ) from error
    scanner_expected = ("SAT", "UNSAT", "SAT", "SAT")
    if scanner_actual != scanner_expected:
        raise SystemExit(
            f"expected scanner results {scanner_expected}, got {scanner_actual}"
        )
    print("bounded scanner span has an in-range witness: SAT")
    print(
        "remaining-space guard vs independent index-plus-length bound: UNSAT mismatch"
    )
    print("removing the pattern-length guard permits an out-of-range span: SAT")
    print("removing the nonnegative-index guard admits index -1: SAT")


if __name__ == "__main__":
    main()
