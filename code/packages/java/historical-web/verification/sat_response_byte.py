"""SAT miter for Java byte signedness in the HTTP/0.9 response decoder."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path


def _equivalent(left: int, right: int) -> list[tuple[int, ...]]:
    return [(-left, right), (left, -right)]


def _or_equivalent(output: int, inputs: list[int]) -> list[tuple[int, ...]]:
    clauses = [(-item, output) for item in inputs]
    clauses.append((-output, *inputs))
    return clauses


def _cnf(query: str) -> str:
    """Encode one shared byte, its Java zero/sign extensions, and comparison."""
    raw = list(range(1, 9))  # byte bits, least significant first
    unsigned = list(range(9, 41))
    signed = list(range(41, 73))
    unsigned_gt_127, signed_wide, signed_gt_127 = 73, 74, 75
    admitted_unsigned, admitted_signed = 76, 77
    clauses: list[tuple[int, ...]] = []

    for bit in range(8):
        clauses.extend(_equivalent(unsigned[bit], raw[bit]))
        clauses.extend(_equivalent(signed[bit], raw[bit]))
    for bit in range(8, 32):
        clauses.append((-unsigned[bit],))  # Byte.toUnsignedInt zero-extends.
        clauses.extend(_equivalent(signed[bit], raw[7]))  # Java byte widens signed.

    # Unsigned integer > 127 iff any bit 7..31 is set.
    clauses.extend(_or_equivalent(unsigned_gt_127, unsigned[7:]))
    # Signed integer > 127 iff sign is clear and a magnitude bit 7..30 is set.
    clauses.extend(_or_equivalent(signed_wide, signed[7:31]))
    clauses.extend(
        [
            (-signed_gt_127, -signed[31]),
            (-signed_gt_127, signed_wide),
            (signed[31], -signed_wide, signed_gt_127),
        ]
    )

    # Acceptance means the source's rejection comparison was false.
    clauses.extend(_equivalent(admitted_unsigned, -unsigned_gt_127))
    clauses.extend(_equivalent(admitted_signed, -signed_gt_127))

    if query == "legal_ascii":
        clauses.extend([(-raw[7],), (admitted_unsigned,)])
    elif query == "correct_high_byte_rejected":
        clauses.extend([(raw[7],), (admitted_unsigned,)])
    elif query == "correct_low_byte_rejected":
        clauses.extend([(-raw[7],), (unsigned_gt_127,)])
    elif query == "signed_mutant_accepts_high_byte":
        clauses.extend([(raw[7],), (admitted_signed,)])
    else:
        raise ValueError(f"unknown query: {query}")

    variable_count = admitted_signed
    lines = [f"p cnf {variable_count} {len(clauses)}"]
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
    legal = _solve(_cnf("legal_ascii"))
    high_rejected = _solve(_cnf("correct_high_byte_rejected"))
    low_rejected = _solve(_cnf("correct_low_byte_rejected"))
    mutant = _solve(_cnf("signed_mutant_accepts_high_byte"))
    expected = ("SAT", "UNSAT", "UNSAT", "SAT")
    actual = (legal, high_rejected, low_rejected, mutant)
    if actual != expected:
        raise SystemExit(f"expected {expected}, got {actual}")
    print("legal ASCII response octet: SAT")
    print("unsigned Java conversion accepts a high-bit octet: UNSAT")
    print("unsigned Java conversion rejects a low-bit octet: UNSAT")
    print("signed-widening comparison mutant accepts a high-bit octet: SAT")


if __name__ == "__main__":
    main()
