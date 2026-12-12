"""Bounded SAT check for HTTP/0.9's guarded request-address extraction."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path


class CNF:
    """Small Tseitin encoder over signed DIMACS literals."""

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
        out = self.var()
        self.clause(-out, left)
        self.clause(-out, right)
        self.clause(out, -left, -right)
        return out

    def or_gate(self, left: int, right: int) -> int:
        out = self.var()
        self.clause(-left, out)
        self.clause(-right, out)
        self.clause(left, right, -out)
        return out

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

    def equals_constant(self, bits: list[int], value: int) -> int:
        return self.and_many(
            [bit if value & (1 << index) else -bit for index, bit in enumerate(bits)]
        )

    def at_least(self, bits: list[int], minimum: int) -> int:
        """Unsigned >= constant using an MSB-dominant bit recurrence."""
        truth = self.var()
        self.clause(truth)
        result = truth
        for index, bit in enumerate(bits):
            if minimum & (1 << index):
                result = self.and_gate(bit, result)
            else:
                result = self.or_gate(bit, result)
        return result

    def dimacs(self) -> str:
        lines = [f"p cnf {self.next_var - 1} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _model(query: str, *, width: int) -> str:
    model = CNF()
    # A bounded wire length and a selector for LF (1 byte) versus CRLF
    # (2 bytes). `crlf` false means LF. Prefix and final-LF guards imply L>=5.
    wire_length = [model.var() for _ in range(width)]
    crlf = model.var()
    model.clause(model.at_least(wire_length, 5))

    # Source computes n = L - 4 - ending and rejects n <= 0 before
    # binary_part(wire, 4, n). Within this finite domain, n>0 is exactly the
    # disjunction below. The canonical side states the range property directly:
    # the extracted span is nonempty and ends before the line terminator.
    lf_long_enough = model.at_least(wire_length, 6)
    crlf_long_enough = model.at_least(wire_length, 7)
    source_success = model.or_gate(
        model.and_gate(-crlf, lf_long_enough),
        model.and_gate(crlf, crlf_long_enough),
    )

    # Independent safe-span condition: endpoint is L-ending and the span
    # [4, endpoint) contains at least one byte. Its arithmetic form reduces to
    # these two minimum lengths, without using the source `length` variable.
    canonical_safe_span = model.or_gate(
        model.and_gate(-crlf, model.at_least(wire_length, 6)),
        model.and_gate(crlf, model.at_least(wire_length, 7)),
    )

    if query == "legal":
        model.clause(source_success)
        model.clause(model.equals_constant(wire_length, 6))
        model.clause(-crlf)
    elif query == "mismatch":
        model.clause(-source_success, -canonical_safe_span)
        model.clause(source_success, canonical_safe_span)
    elif query == "missing_positive_guard":
        # With that guard removed, `GET ` followed by LF makes n=0.
        model.clause(model.equals_constant(wire_length, 5))
        model.clause(-crlf)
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
    for width in (8, 64):
        actual = tuple(
            _solve(_model(query, width=width))
            for query in ("legal", "mismatch", "missing_positive_guard")
        )
        expected = ("SAT", "UNSAT", "SAT")
        if actual != expected:
            raise SystemExit(f"{width}-bit domain: expected {expected}, got {actual}")
        print(f"{width}-bit wire length: legal guarded span SAT")
        print(f"{width}-bit wire length: source/canonical safe-span mismatch UNSAT")
        print(
            f"{width}-bit wire length: missing positive-length guard admits empty span SAT"
        )


if __name__ == "__main__":
    main()
