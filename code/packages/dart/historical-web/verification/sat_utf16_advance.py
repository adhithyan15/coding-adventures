"""Bounded SAT check for the Dart UTF-16 paired-surrogate scanner step."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path


def _forbid(assignments: list[tuple[int, bool]]) -> tuple[int, ...]:
    return tuple(-var if value else var for var, value in assignments)


class _Cnf:
    """Small Tseitin encoder for the independent 16-bit classifier miter."""

    def __init__(self) -> None:
        self.count = 0
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        self.count += 1
        return self.count

    def constant(self, value: bool) -> int:
        variable = self.var()
        self.clauses.append((variable if value else -variable,))
        return variable

    def and_(self, left: int, right: int) -> int:
        out = self.var()
        self.clauses.extend(((-left, -right, out), (left, -out), (right, -out)))
        return out

    def or_(self, left: int, right: int) -> int:
        out = self.var()
        self.clauses.extend(((left, right, -out), (-left, out), (-right, out)))
        return out

    def not_(self, value: int) -> int:
        out = self.var()
        self.clauses.extend(((-value, -out), (value, out)))
        return out

    def xor(self, left: int, right: int) -> int:
        out = self.var()
        self.clauses.extend(
            (
                (-left, -right, -out),
                (left, right, -out),
                (left, -right, out),
                (-left, right, out),
            )
        )
        return out

    def xnor_constant(self, value: int, expected: bool) -> int:
        return value if expected else self.not_(value)

    def ge_constant(self, bits: list[int], constant: int) -> int:
        equal = self.constant(True)
        greater = self.constant(False)
        for bit_index in reversed(range(16)):
            bit = bits[bit_index]
            expected = bool(constant & (1 << bit_index))
            equal_bit = self.xnor_constant(bit, expected)
            if not expected:
                greater = self.or_(greater, self.and_(equal, bit))
            equal = self.and_(equal, equal_bit)
        return self.or_(greater, equal)

    def in_range(self, bits: list[int], lower: int, upper: int) -> int:
        ge_lower = self.ge_constant(bits, lower)
        ge_after_upper = self.ge_constant(bits, upper + 1)
        below_upper = self.not_(ge_after_upper)
        return self.and_(ge_lower, below_upper)

    def prefix(self, bits: list[int], value: int) -> int:
        terms = [
            self.xnor_constant(bits[index], bool(value & (1 << (index - 10))))
            for index in range(10, 16)
        ]
        result = terms[0]
        for term in terms[1:]:
            result = self.and_(result, term)
        return result

    def dimacs(self, assertions: list[int]) -> str:
        clauses = [*self.clauses, *((assertion,) for assertion in assertions)]
        lines = [f"p cnf {self.count} {len(clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in clauses)
        return "\n".join(lines) + "\n"


def _classifier_miter(
    *, mutate_range: bool = False, mutate_prefix: bool = False
) -> str:
    """Compare source-style ranges with an independent six-bit prefix mask."""
    cnf = _Cnf()
    unit = [cnf.var() for _ in range(16)]
    high_upper = 0xDC00 if mutate_range else 0xDBFF
    source_high = cnf.in_range(unit, 0xD800, high_upper)
    source_low = cnf.in_range(unit, 0xDC00, 0xDFFF)
    mask_high = cnf.prefix(unit, 0x37 if mutate_prefix else 0x36)
    mask_low = cnf.prefix(unit, 0x37)
    mismatches = [cnf.xor(source_high, mask_high), cnf.xor(source_low, mask_low)]
    mismatch = cnf.or_(mismatches[0], mismatches[1])
    return cnf.dimacs([mismatch])


def _cnf(*, check_next_unit: bool, require_negative_remaining: bool) -> str:
    """Bit-blast `remaining - 2` for a high surrogate scanner transition."""
    width = 64
    remaining = list(range(1, width + 1))
    after_advance = list(range(width + 1, 2 * width + 1))
    carry = list(range(2 * width + 1, 3 * width + 2))
    clauses: list[tuple[int, ...]] = [(-carry[0],)]

    # Dart VM String.length and String indices are nonnegative signed integers.
    # The scan loop is at an existing code unit, so source.length - index >= 1.
    clauses.append((-remaining[-1],))
    clauses.append(tuple(remaining[:-1]))

    # A high surrogate can consume two units only if index + 1 < length.
    # Since index < length, that is equivalent to remaining >= 2.
    if check_next_unit:
        clauses.append(
            _forbid(
                [
                    (variable, bool(1 & (1 << bit)))
                    for bit, variable in enumerate(remaining)
                ]
            )
        )

    # Subtract two as 64-bit two's-complement addition; no signed underflow is
    # possible when the source's next-unit guard is present.
    constant = (1 << width) - 2
    for bit in range(width):
        a, out, carry_in, carry_out = (
            remaining[bit],
            after_advance[bit],
            carry[bit],
            carry[bit + 1],
        )
        addend = bool(constant & (1 << bit))
        for a_value in (False, True):
            for carry_value in (False, True):
                total = int(a_value) + int(carry_value) + int(addend)
                for out_value in (False, True):
                    for next_value in (False, True):
                        if (out_value, next_value) != (
                            bool(total & 1),
                            bool(total >> 1),
                        ):
                            clauses.append(
                                _forbid(
                                    [
                                        (a, a_value),
                                        (carry_in, carry_value),
                                        (out, out_value),
                                        (carry_out, next_value),
                                    ]
                                )
                            )

    if require_negative_remaining:
        clauses.append((after_advance[-1],))

    count = 3 * width + 1
    lines = [f"p cnf {count} {len(clauses)}"]
    lines.extend(" ".join(map(str, clause)) + " 0" for clause in clauses)
    return "\n".join(lines) + "\n"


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
    legal = _solve(_cnf(check_next_unit=True, require_negative_remaining=False))
    guarded_bad_step = _solve(
        _cnf(check_next_unit=True, require_negative_remaining=True)
    )
    mutant_bad_step = _solve(
        _cnf(check_next_unit=False, require_negative_remaining=True)
    )
    classifier_miter = _solve(_classifier_miter())
    widened_range = _solve(_classifier_miter(mutate_range=True))
    changed_prefix = _solve(_classifier_miter(mutate_prefix=True))
    expected = ("SAT", "UNSAT", "SAT", "UNSAT", "SAT", "SAT")
    actual = (
        legal,
        guarded_bad_step,
        mutant_bad_step,
        classifier_miter,
        widened_range,
        changed_prefix,
    )
    if actual != expected:
        raise SystemExit(f"expected {expected}, got {actual}")
    print("well-bounded UTF-16 high-surrogate advance: SAT")
    print("guarded advance beyond source length: UNSAT")
    print("mutant without next-code-unit guard: SAT")
    print("16-bit range classifier vs independent prefix mask: UNSAT")
    print("widened high-surrogate range mutant: SAT")
    print("changed high-surrogate prefix mutant: SAT")


if __name__ == "__main__":
    main()
