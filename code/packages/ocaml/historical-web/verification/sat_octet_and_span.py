"""Bounded SAT checks for authenticated HWEB20 byte and scanner guards.

The address query checks the source's unsigned octet interval against an
independent exact-value set. The scanner query bit-blasts the authenticated
subtraction span guard against a widened mathematical sum for nonnegative
16-bit lengths and indexes. Neither query proves parsing or UTF-8 decoding.
"""

from __future__ import annotations

import os
import re
import subprocess
from pathlib import Path

LOW, HIGH = 0x21, 0x7E
WIDTH = 16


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

    def pin(self, bits: list[int], value: int) -> None:
        """Assign one complete little-endian bit vector with unit clauses."""
        for index, bit in enumerate(bits):
            self.clause(bit if (value >> index) & 1 else -bit)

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

    def add_bits(self, left: list[int], right: list[int], carry: int) -> list[int]:
        result: list[int] = []
        for a, b in zip(left, right, strict=True):
            ab = self.xor_gate(a, b)
            result.append(self.xor_gate(ab, carry))
            carry = self.or_gate(self.and_gate(a, b), self.and_gate(ab, carry))
        return result

    def le_bits(self, left: list[int], right: list[int]) -> int:
        equal = self.var()
        self.clause(equal)
        less = self.var()
        self.clause(-less)
        for a, b in zip(reversed(left), reversed(right), strict=True):
            less = self.or_gate(less, self.and_many([equal, -a, b]))
            equal = self.and_gate(equal, -self.xor_gate(a, b))
        return self.or_gate(less, equal)

    def signed_le_bits(self, left: list[int], right: list[int]) -> int:
        left_negative, right_negative = left[-1], right[-1]
        same_sign = -self.xor_gate(left_negative, right_negative)
        unsigned_le = self.le_bits(left, right)
        return self.or_gate(
            self.and_gate(left_negative, -right_negative),
            self.and_gate(same_sign, unsigned_le),
        )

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

    def exact_values(self, bits: list[int], low: int, high: int) -> int:
        return self.or_many(
            [
                self.and_many(
                    [
                        bit if (value >> index) & 1 else -bit
                        for index, bit in enumerate(bits)
                    ]
                )
                for value in range(low, high + 1)
            ]
        )

    def dimacs(self) -> str:
        lines = [f"p cnf {self.next_var - 1} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def source_bounds() -> tuple[int, int]:
    source = PACKAGE / "src/coding_adventures_historical_web.ml"
    text = source.read_text(encoding="utf-8")
    match = re.search(
        r"let\s+encode_http09_request\s+address\s*=.*?"
        r"let\s+c\s*=\s*Char\.code\s+address\.\[i\]\s+in\s*"
        r"if\s+c\s*<\s*(0x[0-9a-fA-F]+)\s*\|\|\s*"
        r"c\s*>\s*(0x[0-9a-fA-F]+)\s+then\s+error\s+Invalid_address",
        text,
        re.DOTALL,
    )
    if match is None:
        raise SystemExit("OCaml address guard drifted from authenticated source shape")
    bounds = tuple(int(value, 16) for value in match.groups())
    if bounds != (LOW, HIGH):
        raise SystemExit(
            f"expected printable octet bounds 0x21..0x7e, found {bounds!r}"
        )
    return bounds


def authenticate_span_guard() -> None:
    source = PACKAGE / "src/coding_adventures_historical_web.ml"
    text = source.read_text(encoding="utf-8")
    shape = re.compile(
        r"let\s+has_at\s+b\s+i\s+s\s*=\s*"
        r"let\s+pattern_length\s*=\s*String\.length\s+s\s+in\s*"
        r"if\s+i\s*<\s*0\s*\|\|\s*pattern_length\s*>\s*b\.length\s*-\s*i\s+then\s+false\s+else\s+"
        r"let\s+j\s*=\s*ref\s+0\s+in\s*while\s+!j\s*<\s*pattern_length\s*&&\s*"
        r"b\.source\.\[i\s*\+\s*!j\]\s*=\s*s\.\[!j\]\s+do\s+incr\s+j\s+done\s*;\s*"
        r"!j\s*=\s*pattern_length",
        re.DOTALL,
    )
    if shape.search(text) is None:
        raise SystemExit(
            "OCaml indexed scanner span guard drifted from authenticated source shape"
        )


def address_miter(query: str, low: int, high: int) -> str:
    model = CNF()
    bits = [model.var() for _ in range(8)]
    source_accept = model.and_gate(
        model.ge_constant(bits, low), model.le_constant(bits, high)
    )
    if query == "legal_octet":
        model.clause(source_accept)
    elif query == "octet_mismatch":
        exact = model.exact_values(bits, low, high)
        model.clause(-source_accept, -exact)
        model.clause(source_accept, exact)
    elif query in {"lower_guard_removed", "upper_guard_removed"}:
        value = low - 1 if query == "lower_guard_removed" else high + 1
        other_bound = (
            model.le_constant(bits, high)
            if value < low
            else model.ge_constant(bits, low)
        )
        model.clause(other_bound)
        model.pin(bits, value)
    else:
        raise ValueError(query)
    return model.dimacs()


def span_miter(query: str) -> str:
    model = CNF()
    index, total, pattern = ([model.var() for _ in range(WIDTH)] for _ in range(3))
    # The 16-bit SAT domain models nonnegative OCaml int offsets/lengths.
    model.clause(-total[-1])
    model.clause(-pattern[-1])
    nonnegative_index = -index[-1]

    one = model.var()
    model.clause(one)
    remaining = model.add_bits(total, [-bit for bit in index], one)
    # On nonnegative 16-bit operands, total-index lies in [-32767,32767].
    source_accept = model.and_gate(
        nonnegative_index, model.signed_le_bits(pattern, remaining)
    )

    zero = model.var()
    model.clause(zero)
    # Widen before adding, so the independent predicate is mathematical.
    index_wide, pattern_wide = index + [-zero], pattern + [-zero]
    total_wide = total + [-zero]
    span_end = model.add_bits(index_wide, pattern_wide, -one)
    canonical = model.and_gate(nonnegative_index, model.le_bits(span_end, total_wide))

    if query == "legal_span":
        model.clause(source_accept)
        for vector, value in ((index, 3), (total, 9), (pattern, 4)):
            model.pin(vector, value)
    elif query == "span_mismatch":
        model.clause(-source_accept, -canonical)
        model.clause(source_accept, canonical)
    elif query == "negative_index_guard_removed":
        without_guard = model.signed_le_bits(pattern, remaining)
        model.clause(without_guard)
        model.clause(index[-1])
        for vector, value in ((total, 0), (pattern, 0)):
            model.pin(vector, value)
    elif query == "pattern_length_guard_removed":
        model.clause(nonnegative_index)
        model.clause(-canonical)
        for vector, value in ((index, 0), (total, 0), (pattern, 1)):
            model.pin(vector, value)
    else:
        raise ValueError(query)
    return model.dimacs()


def solve(cnf: str) -> str:
    bridge = ROOT / "code/packages/python/historical-web/verification/go_sat"
    go = os.environ.get("HWEB_GO", "/workspace/.coding-adventures-tools/go/bin/go")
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
    low, high = source_bounds()
    authenticate_span_guard()
    address_queries = (
        "legal_octet",
        "octet_mismatch",
        "lower_guard_removed",
        "upper_guard_removed",
    )
    address_expected = ("SAT", "UNSAT", "SAT", "SAT")
    address_actual = tuple(
        solve(address_miter(query, low, high)) for query in address_queries
    )
    if address_actual != address_expected:
        raise SystemExit(
            f"address SAT results {address_actual!r}, expected {address_expected!r}"
        )
    span_queries = (
        "legal_span",
        "span_mismatch",
        "negative_index_guard_removed",
        "pattern_length_guard_removed",
    )
    span_expected = ("SAT", "UNSAT", "SAT", "SAT")
    span_actual = tuple(solve(span_miter(query)) for query in span_queries)
    if span_actual != span_expected:
        raise SystemExit(
            f"span SAT results {span_actual!r}, expected {span_expected!r}"
        )
    print(
        f"source address interval {low:#04x}..{high:#04x}: legal SAT, mismatch UNSAT, endpoint controls SAT"
    )
    print(
        "source scanner span guard: 16-bit nonnegative domain, mismatch UNSAT, guard-removal controls SAT"
    )


PACKAGE = Path(__file__).resolve().parents[1]
ROOT = PACKAGE.parents[3]

if __name__ == "__main__":
    main()
