"""Bounded SAT miter for Perl HWEB14 Unicode-scalar admission ranges."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path


class Cnf:
    def __init__(self) -> None:
        self.variables = 0
        self.clauses: list[tuple[int, ...]] = []

    def variable(self) -> int:
        self.variables += 1
        return self.variables

    def and_gate(self, *inputs: int) -> int:
        output = self.variable()
        for item in inputs:
            self.clauses.append((-output, item))
        self.clauses.append((output, *(-item for item in inputs)))
        return output

    def or_gate(self, *inputs: int) -> int:
        output = self.variable()
        for item in inputs:
            self.clauses.append((-item, output))
        self.clauses.append((-output, *inputs))
        return output

    def not_gate(self, item: int) -> int:
        output = self.variable()
        self.clauses.extend([(-output, -item), (output, item)])
        return output

    def equivalent(self, left: int, right: int) -> None:
        self.clauses.extend([(-left, right), (left, -right)])

    def compare_constant(self, bits: list[int], value: int) -> tuple[int, int]:
        less = self.variable()
        equal = self.variable()
        self.clauses.extend([(-less,), (equal,)])
        for bit in range(len(bits) - 1, -1, -1):
            variable = bits[bit]
            if value & (1 << bit):
                less = self.or_gate(less, self.and_gate(equal, -variable))
            equal = self.and_gate(equal, variable if value & (1 << bit) else -variable)
        return less, equal

    def less_than_constant(self, bits: list[int], value: int) -> int:
        return self.compare_constant(bits, value)[0]

    def greater_than_constant(self, bits: list[int], value: int) -> int:
        less, equal = self.compare_constant(bits, value)
        return self.and_gate(-less, -equal)

    def xor_gate(self, left: int, right: int) -> int:
        output = self.variable()
        self.clauses.extend(
            [
                (-left, -right, -output),
                (left, right, -output),
                (left, -right, output),
                (-left, right, output),
            ]
        )
        return output

    def dimacs(self) -> str:
        lines = [f"p cnf {self.variables} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _formula(
    query: str,
    *,
    width: int,
    weaken_upper_bound: bool = False,
    weaken_surrogate_guard: bool = False,
) -> str:
    """Compare the source-style predicate with disjoint canonical scalar ranges."""
    cnf = Cnf()
    codepoint = [cnf.variable() for _ in range(width)]

    above_max = cnf.greater_than_constant(codepoint, 0x10FFFF)
    below_surrogates = cnf.less_than_constant(codepoint, 0xD800)
    above_surrogates = cnf.greater_than_constant(codepoint, 0xDFFF)

    if weaken_upper_bound:
        in_range = cnf.variable()
        cnf.clauses.append((in_range,))
    else:
        in_range = cnf.not_gate(above_max)
    if weaken_surrogate_guard:
        not_surrogate = cnf.variable()
        cnf.clauses.append((not_surrogate,))
    else:
        not_surrogate = cnf.or_gate(below_surrogates, above_surrogates)
    source_accepts = cnf.and_gate(in_range, not_surrogate)

    # Independent canonical partition: [0, D7FF] union [E000, 10FFFF].
    canonical_low = cnf.not_gate(cnf.greater_than_constant(codepoint, 0xD7FF))
    canonical_high_start = cnf.not_gate(cnf.less_than_constant(codepoint, 0xE000))
    canonical_high_end = cnf.not_gate(cnf.greater_than_constant(codepoint, 0x10FFFF))
    canonical_high = cnf.and_gate(canonical_high_start, canonical_high_end)
    canonical_accepts = cnf.or_gate(canonical_low, canonical_high)

    if query == "mismatch":
        mismatch = cnf.xor_gate(source_accepts, canonical_accepts)
        cnf.clauses.append((mismatch,))
    elif query == "legal_scalar":
        cnf.clauses.extend([(source_accepts,), (canonical_accepts,)])
    elif query == "weakened_accepts_above_unicode":
        if not weaken_upper_bound:
            raise ValueError("mutant query needs weakened upper bound")
        cnf.clauses.extend([(source_accepts,), (above_max,)])
    elif query == "weakened_accepts_surrogate":
        if not weaken_surrogate_guard:
            raise ValueError("surrogate mutant query needs weakened guard")
        witness = 0xD800
        for bit, variable in enumerate(codepoint):
            cnf.clauses.append((variable if witness & (1 << bit) else -variable,))
        cnf.clauses.append((source_accepts,))
    else:
        raise ValueError(f"unknown query: {query}")
    return cnf.dimacs()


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
    for width in (32, 64):
        actual = (
            _solve(_formula("mismatch", width=width)),
            _solve(_formula("legal_scalar", width=width)),
            _solve(
                _formula(
                    "weakened_accepts_above_unicode",
                    width=width,
                    weaken_upper_bound=True,
                )
            ),
            _solve(
                _formula(
                    "weakened_accepts_surrogate",
                    width=width,
                    weaken_surrogate_guard=True,
                )
            ),
        )
        expected = ("UNSAT", "SAT", "SAT", "SAT")
        if actual != expected:
            raise SystemExit(f"{width}-bit expected {expected}, got {actual}")
        print(f"{width}-bit source/canonical range miter: UNSAT")
        print(f"{width}-bit non-vacuous valid scalar: SAT")
        print(f"{width}-bit missing upper-bound mutant: SAT")
        print(f"{width}-bit missing surrogate-guard mutant: SAT")


if __name__ == "__main__":
    main()
