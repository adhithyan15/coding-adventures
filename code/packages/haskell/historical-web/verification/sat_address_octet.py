"""Bounded SAT miter for HWEB18's Haskell HTTP address octet guard.

The source-side predicate is extracted from ``HistoricalWeb.hs`` at runtime,
so changing its operators or bounds makes this check fail closed.  Each query
uses one complete Word8 value.  This proves only the per-octet address
classification, not request framing or parser behavior.
"""

from __future__ import annotations

import os
import re
import subprocess
from pathlib import Path


class CNF:
    """Small Tseitin encoder whose literals use DIMACS signed integers."""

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
        """Unsigned >= by MSB-first lexicographic comparison."""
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

    def canonical_membership(self, bits: list[int], low: int, high: int) -> int:
        """Independent truth-table form: OR of exact accepted byte values."""
        matches = []
        for value in range(low, high + 1):
            matches.append(
                self.and_many(
                    [
                        bit if (value >> index) & 1 else -bit
                        for index, bit in enumerate(bits)
                    ]
                )
            )
        return self.or_many(matches)

    def dimacs(self) -> str:
        lines = [f"p cnf {self.next_var - 1} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _source_bounds() -> tuple[int, int]:
    """Authenticate the exact source rejection guard and return its bounds."""
    source = Path(__file__).resolve().parents[1] / "src/HistoricalWeb.hs"
    text = source.read_text(encoding="utf-8")
    match = re.search(
        r"B\.findIndex\s*\(\\b\s*->\s*b\s*<\s*(0x[0-9a-fA-F]+)"
        r"\s*\|\|\s*b\s*>\s*(0x[0-9a-fA-F]+)\)\s*addr",
        text,
    )
    if match is None:
        raise SystemExit(
            "Haskell address guard drifted from authenticated source shape"
        )
    rejected_below, rejected_above = (int(value, 16) for value in match.groups())
    # The rejection comparisons are strict: b < lower || b > upper.
    bounds = (rejected_below, rejected_above)
    if bounds != (0x21, 0x7E):
        raise SystemExit(
            f"Haskell address guard bounds {bounds!r} differ from HWEB18's 0x21..0x7e"
        )
    return bounds


def _source_surrogate_bounds() -> tuple[int, int]:
    """Authenticate the exact `findBad` range guard in the Haskell source."""
    source = Path(__file__).resolve().parents[1] / "src/HistoricalWeb.hs"
    text = source.read_text(encoding="utf-8")
    match = re.search(
        r"findBad\s*!i\s*\(c:cs\).*?let\s+n\s*=\s*ord\s+c,\s*"
        r"n\s*>=\s*(0x[0-9a-fA-F]+)\s*&&\s*n\s*<=\s*(0x[0-9a-fA-F]+)\s*="
        r"\s*Just\s+i",
        text,
        re.DOTALL,
    )
    if match is None:
        raise SystemExit(
            "Haskell Unicode guard drifted from authenticated source shape"
        )
    bounds = tuple(int(value, 16) for value in match.groups())
    if bounds != (0xD800, 0xDFFF):
        raise SystemExit(
            f"Haskell Unicode guard bounds {bounds!r} differ from HWEB18's 0xd800..0xdfff"
        )
    return bounds


def _miter(query: str, low: int, high: int) -> str:
    model = CNF()
    bits = [model.var() for _ in range(8)]
    lower = model.ge_constant(bits, low)
    upper = model.le_constant(bits, high)
    source_accept = model.and_gate(lower, upper)
    if query == "legal":
        model.clause(source_accept)
    elif query == "mismatch":
        independent = model.canonical_membership(bits, low, high)
        model.clause(-source_accept, -independent)
        model.clause(source_accept, independent)
    elif query in {"lower_guard_removed", "upper_guard_removed"}:
        # Keep the other guard and pin the nearest excluded byte.
        value = low - 1 if query == "lower_guard_removed" else high + 1
        if not 0 <= value <= 0xFF:
            raise SystemExit(f"no adjacent Word8 boundary for {query}")
        model.clause(upper if query == "lower_guard_removed" else lower)
        model.clause(
            *(bit if (value >> index) & 1 else -bit for index, bit in enumerate(bits))
        )
    else:
        raise ValueError(f"unknown SAT query: {query}")
    return model.dimacs()


def _scalar_miter(query: str, low: int, high: int) -> str:
    """Compare the source interval with a 21-bit Unicode high-prefix check."""
    model = CNF()
    bits = [model.var() for _ in range(21)]
    # GHC Char ordinals range through U+10FFFF, including surrogate code
    # points. Constraining the 21-bit value to this range models actual `ord`
    # results while retaining real surrogate witnesses.
    model.clause(model.le_constant(bits, 0x10FFFF))
    source_reject = model.and_gate(
        model.ge_constant(bits, low), model.le_constant(bits, high)
    )
    # U+D800..U+DFFF has five leading zero bits (20..16), then prefix 11011
    # in bits 15..11. The remaining eleven bits are unconstrained.
    prefix_terms = [-bits[index] for index in range(16, 21)]
    prefix_terms.extend(
        bits[index] if (0x1B >> (index - 11)) & 1 else -bits[index]
        for index in range(11, 16)
    )
    prefix_reject = model.and_many(prefix_terms)

    if query == "scalar_mismatch":
        model.clause(-source_reject, -prefix_reject)
        model.clause(source_reject, prefix_reject)
    elif query == "legal_scalar":
        # U+E000 is a valid scalar immediately above the surrogate block.
        model.clause(-source_reject)
        model.clause(
            *(bit if (0xE000 >> index) & 1 else -bit for index, bit in enumerate(bits))
        )
    elif query == "surrogate_candidate":
        # GHC Char can represent this surrogate code point via `chr`.
        model.clause(source_reject)
        model.clause(
            *(bit if (0xD800 >> index) & 1 else -bit for index, bit in enumerate(bits))
        )
    elif query in {"lower_guard_expanded", "upper_guard_expanded"}:
        changed_low = low - 1 if query == "lower_guard_expanded" else low
        changed_high = high + 1 if query == "upper_guard_expanded" else high
        changed_reject = model.and_gate(
            model.ge_constant(bits, changed_low), model.le_constant(bits, changed_high)
        )
        value = low - 1 if query == "lower_guard_expanded" else high + 1
        model.clause(changed_reject)
        model.clause(
            *(bit if (value >> index) & 1 else -bit for index, bit in enumerate(bits))
        )
        # The independent prefix predicate rejects neither adjacent scalar.
        model.clause(-prefix_reject)
    else:
        raise ValueError(f"unknown scalar SAT query: {query}")
    return model.dimacs()


def _solve(cnf: str) -> str:
    root = Path(__file__).resolve().parents[5]
    bridge = root / "code/packages/python/historical-web/verification/go_sat"
    result = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "."],
        cwd=bridge,
        input=cnf,
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
    )
    return result.stdout.strip().upper()


def main() -> None:
    low, high = _source_bounds()
    queries = ("legal", "mismatch", "lower_guard_removed", "upper_guard_removed")
    actual = tuple(_solve(_miter(query, low, high)) for query in queries)
    expected = ("SAT", "UNSAT", "SAT", "SAT")
    if actual != expected:
        raise SystemExit(
            f"expected {expected}, got {actual} for bounds {low:#04x}..{high:#04x}"
        )
    print(f"source byte guard {low:#04x}..{high:#04x} has a legal octet: SAT")
    print("source interval differs from the independent exact-value set: UNSAT")
    print(f"removing the lower guard admits {low - 1:#04x}: SAT")
    print(f"removing the upper guard admits {high + 1:#04x}: SAT")

    scalar_low, scalar_high = _source_surrogate_bounds()
    scalar_queries = (
        "legal_scalar",
        "surrogate_candidate",
        "scalar_mismatch",
        "lower_guard_expanded",
        "upper_guard_expanded",
    )
    scalar_actual = tuple(
        _solve(_scalar_miter(query, scalar_low, scalar_high))
        for query in scalar_queries
    )
    scalar_expected = ("SAT", "SAT", "UNSAT", "SAT", "SAT")
    if scalar_actual != scalar_expected:
        raise SystemExit(
            f"expected {scalar_expected}, got {scalar_actual} for Unicode bounds "
            f"{scalar_low:#06x}..{scalar_high:#06x}"
        )
    print("valid scalar U+E000 is outside the source surrogate guard: SAT")
    print("source surrogate guard rejects GHC Char U+D800: SAT")
    print("source surrogate interval differs from the independent prefix: UNSAT")
    print("expanding the lower guard rejects adjacent scalar U+D7FF: SAT")
    print("expanding the upper guard rejects adjacent scalar U+E000: SAT")


if __name__ == "__main__":
    main()
