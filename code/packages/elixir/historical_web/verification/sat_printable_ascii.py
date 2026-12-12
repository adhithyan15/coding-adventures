"""SAT miter for Elixir HWEB16's printable HTTP address-byte predicate.

The source predicate is ``byte >= 0x21 and byte <= 0x7e``.  This model
compares that unsigned 8-bit interval check with an independently generated
canonical set of the 94 accepted octet values.
"""

from __future__ import annotations

import os
import subprocess
from pathlib import Path


class CNF:
    """Small Tseitin encoder with signed integer literals."""

    def __init__(self) -> None:
        self.next_var = 1
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        result = self.next_var
        self.next_var += 1
        return result

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def equivalent(self, left: int, right: int) -> None:
        self.clause(-left, right)
        self.clause(left, -right)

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

    def unsigned_ge_constant(self, bits: list[int], constant: int) -> int:
        """Build x >= constant by a most-significant-bit lexicographic walk."""
        true = self.var()
        self.clause(true)
        result = true
        for bit in range(8):
            if (constant >> bit) & 1:
                result = self.and_gate(bits[bit], result)
            else:
                result = self.or_gate(bits[bit], result)
        return result

    def unsigned_le_constant(self, bits: list[int], constant: int) -> int:
        """Build x <= constant by a most-significant-bit lexicographic walk."""
        true = self.var()
        self.clause(true)
        result = true
        for bit in range(8):
            if (constant >> bit) & 1:
                result = self.or_gate(-bits[bit], result)
            else:
                result = self.and_gate(-bits[bit], result)
        return result

    def source_accept(self, bits: list[int]) -> int:
        lower = self.unsigned_ge_constant(bits, 0x21)
        upper = self.unsigned_le_constant(bits, 0x7E)
        return self.and_gate(lower, upper)

    def canonical_accept(self, bits: list[int]) -> int:
        """Classify by a disjunction of exact 8-bit values, not interval logic."""
        alternatives: list[int] = []
        for value in range(0x21, 0x7F):
            equal_bits = [
                bits[index] if (value >> index) & 1 else -bits[index]
                for index in range(8)
            ]
            alternatives.append(self.and_many(equal_bits))
        return self.or_many(alternatives)

    def dimacs(self) -> str:
        lines = [f"p cnf {self.next_var - 1} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _miter(*, query: str) -> str:
    model = CNF()
    bits = [model.var() for _ in range(8)]  # Source integer's exact 0..255 domain.
    source = model.source_accept(bits)

    if query == "legal":
        model.clause(source)
    elif query == "mismatch":
        canonical = model.canonical_accept(bits)
        # Assert XOR: a counterexample must disagree with the independent set.
        model.clause(-source, -canonical)
        model.clause(source, canonical)
    elif query in {"lower_guard_disabled", "upper_guard_disabled"}:
        # Retain one source comparison and pin the adjacent excluded octet.
        if query == "lower_guard_disabled":
            model.clause(model.unsigned_le_constant(bits, 0x7E))
            value = 0x20
        else:
            model.clause(model.unsigned_ge_constant(bits, 0x21))
            value = 0x7F
        model.clause(
            *(bit if (value >> index) & 1 else -bit for index, bit in enumerate(bits))
        )
        # Removing the relevant guard admits this boundary byte.
    else:
        raise ValueError(f"unknown query: {query}")
    return model.dimacs()


def _solve(cnf: str) -> str:
    root = Path(__file__).resolve().parents[5]
    bridge = root / "code/packages/python/historical-web/verification/go_sat"
    go = os.environ.get("HWEB_GO", "go")
    result = subprocess.run(
        [go, "run", "."],
        cwd=bridge,
        input=cnf,
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
    )
    return result.stdout.strip().upper()


def main() -> None:
    actual = tuple(
        _solve(_miter(query=query))
        for query in (
            "legal",
            "mismatch",
            "lower_guard_disabled",
            "upper_guard_disabled",
        )
    )
    expected = ("SAT", "UNSAT", "SAT", "SAT")
    if actual != expected:
        raise SystemExit(f"expected {expected}, got {actual}")
    print("source printable ASCII interval has a legal byte: SAT")
    print("source interval differs from canonical 94-octet set: UNSAT")
    print("disabling the lower guard admits 0x20: SAT")
    print("disabling the upper guard admits 0x7f: SAT")


if __name__ == "__main__":
    main()
