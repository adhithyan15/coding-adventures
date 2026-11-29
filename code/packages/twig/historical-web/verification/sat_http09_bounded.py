"""Small independent SAT models for the HWEB24 octet and framing rules.

The model is a bounded specification check. Exact Twig source execution is
recorded separately by the optional integration test described in README.md.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path

EXPECTED_TWIG_SHA256 = (
    "ed65f141ccaf13a60321949be5946714827144ccaa4f7649f099e1d0754bedba"
)


class CNF:
    """Minimal Tseitin encoder using signed DIMACS literals."""

    def __init__(self) -> None:
        self.next_variable = 1
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        result = self.next_variable
        self.next_variable += 1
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
        """Unsigned >= constant, with bits ordered least significant first."""
        equal_prefix = self.var()
        self.clause(equal_prefix)
        greater_terms: list[int] = []
        for index in reversed(range(len(bits))):
            bit = bits[index]
            if not minimum & (1 << index):
                greater_terms.append(self.and_gate(equal_prefix, bit))
                equal_prefix = self.and_gate(equal_prefix, -bit)
            else:
                equal_prefix = self.and_gate(equal_prefix, bit)
        return self.or_many([*greater_terms, equal_prefix])

    def at_most(self, bits: list[int], maximum: int) -> int:
        return -self.at_least(bits, maximum + 1)

    def dimacs(self) -> str:
        lines = [f"p cnf {self.next_variable - 1} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _byte_admission_model(kind: str, query: str) -> str:
    model = CNF()
    octet = [model.var() for _ in range(8)]
    source_admitted = (
        model.and_gate(model.at_least(octet, 0x21), model.at_most(octet, 0x7E))
        if kind == "address"
        else model.at_most(octet, 0x7F)
    )
    canonical_admitted = (
        -model.or_gate(model.at_most(octet, 0x20), model.at_least(octet, 0x7F))
        if kind == "address"
        else -octet[7]
    )
    if query == "legal":
        model.clause(source_admitted)
    elif query == "mismatch":
        # Ask for a byte for which the independent rule and admission predicate
        # disagree. Correctly encoded boundaries make this impossible.
        model.clause(source_admitted, canonical_admitted)
        model.clause(-source_admitted, -canonical_admitted)
    elif query == "weakened":
        if kind != "address":
            raise ValueError("the weakened control is specific to address bytes")
        # Omit the lower printable bound; NUL is now a witness.
        weakened = model.at_most(octet, 0x7E)
        model.clause(weakened)
        model.clause(model.equals_constant(octet, 0))
    elif query == "boundary_reject":
        if kind == "address":
            model.clause(model.equals_constant(octet, 0x7F))
        else:
            model.clause(model.equals_constant(octet, 0x80))
        model.clause(source_admitted)
    else:
        raise ValueError(f"unknown query: {query}")
    return model.dimacs()


def _framing_model(query: str) -> str:
    """Model the independent 0..2-byte address plus LF/CRLF frame relation."""
    model = CNF()
    # Two bits encode 0, 1, 2, or 3 content octets; 3 is outside this small
    # check. `final_lf_octet` and `cr_octet` are independent 8-bit octets;
    # `has_cr` says whether the latter occupies the optional pre-LF position.
    address_length = [model.var(), model.var()]
    final_lf_octet = [model.var() for _ in range(8)]
    cr_octet = [model.var() for _ in range(8)]
    has_cr = model.var()
    final_lf = model.equals_constant(final_lf_octet, 0x0A)
    cr_is_cr = model.equals_constant(cr_octet, 0x0D)
    length_is_zero = model.equals_constant(address_length, 0)
    length_is_one = model.equals_constant(address_length, 1)
    length_is_two = model.equals_constant(address_length, 2)
    length_is_three = model.equals_constant(address_length, 3)

    # The accepted frame has a final LF, with an optional preceding CR, and a
    # nonempty address within the small 2-byte cap.
    source_nonempty = model.at_least(address_length, 1)
    source_within_cap = model.at_most(address_length, 2)
    source_ending = model.and_gate(final_lf, model.or_gate(-has_cr, cr_is_cr))
    source_accepted = model.and_gate(
        model.and_gate(source_nonempty, source_within_cap), source_ending
    )
    canonical_address_length = model.or_many([length_is_one, length_is_two])
    canonical_lf = model.equals_constant(final_lf_octet, 0x0A)
    canonical_cr = model.equals_constant(cr_octet, 0x0D)
    canonical_ending = model.and_gate(
        canonical_lf, model.or_gate(-has_cr, canonical_cr)
    )
    canonical_accepted = model.and_gate(canonical_address_length, canonical_ending)

    if query == "legal":
        model.clause(source_accepted)
        model.clause(length_is_one)
        # The optional CR selector is free in this query.
    elif query == "legal_lf":
        model.clause(source_accepted)
        model.clause(length_is_one)
        model.clause(final_lf)
        model.clause(-has_cr)
    elif query == "legal_crlf":
        model.clause(source_accepted)
        model.clause(length_is_one)
        model.clause(final_lf)
        model.clause(has_cr)
        model.clause(cr_is_cr)
    elif query == "mismatch":
        model.clause(source_accepted, canonical_accepted)
        model.clause(-source_accepted, -canonical_accepted)
    elif query == "empty_address_witness":
        # Mutant: remove the nonempty-address check. At length zero, both
        # terminators produce a syntactically framed but forbidden request.
        weakened = model.and_gate(source_within_cap, final_lf)
        model.clause(weakened)
        model.clause(length_is_zero)
    elif query == "wrong_ending_rejected":
        model.clause(source_accepted)
        model.clause(length_is_one)
        model.clause(-final_lf)
    elif query == "missing_lf_guard":
        # Mutant: permit the CR selector without requiring a final LF.
        model.clause(source_nonempty)
        model.clause(source_within_cap)
        model.clause(-final_lf)
        model.clause(has_cr)
        model.clause(cr_is_cr)
    elif query == "over_cap_rejected":
        model.clause(source_accepted)
        model.clause(length_is_three)
    else:
        raise ValueError(f"unknown query: {query}")
    return model.dimacs()


def _solve(dimacs: str) -> str:
    repository = Path(__file__).resolve().parents[5]
    bridge = repository / "code/packages/python/historical-web/verification/go_sat"
    result = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "."],
        cwd=bridge,
        input=dimacs,
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    return result.stdout.strip().upper()


def check(label: str, actual: str, expected: str) -> None:
    if actual != expected:
        raise SystemExit(f"{label}: expected {expected}, got {actual}")


def check_runtime_source() -> None:
    source = Path(__file__).resolve().parents[1] / "http09.tw"
    actual = hashlib.sha256(source.read_bytes()).hexdigest()
    if actual != EXPECTED_TWIG_SHA256:
        raise SystemExit(
            "HWEB24 SAT receipt is pinned to runtime source SHA-256 "
            f"{EXPECTED_TWIG_SHA256}, got {actual}"
        )


def main() -> None:
    check_runtime_source()
    for kind in ("address", "response"):
        check(f"{kind} legal byte", _solve(_byte_admission_model(kind, "legal")), "SAT")
        check(
            f"{kind} boundary rejection",
            _solve(_byte_admission_model(kind, "boundary_reject")),
            "UNSAT",
        )
        check(
            f"{kind} admission mismatch",
            _solve(_byte_admission_model(kind, "mismatch")),
            "UNSAT",
        )
    check(
        "address lower-bound mutant",
        _solve(_byte_admission_model("address", "weakened")),
        "SAT",
    )
    check("legal short LF request", _solve(_framing_model("legal_lf")), "SAT")
    check("legal short CRLF request", _solve(_framing_model("legal_crlf")), "SAT")
    check(
        "wrong request ending rejection",
        _solve(_framing_model("wrong_ending_rejected")),
        "UNSAT",
    )
    check(
        "missing final-LF guard",
        _solve(_framing_model("missing_lf_guard")),
        "SAT",
    )
    check(
        "short framing relation mismatch", _solve(_framing_model("mismatch")), "UNSAT"
    )
    check(
        "empty-address mutant",
        _solve(_framing_model("empty_address_witness")),
        "SAT",
    )
    check(
        "over-cap address rejection",
        _solve(_framing_model("over_cap_rejected")),
        "UNSAT",
    )
    print(
        "Go CDCL bounded spec model: legal byte/request SAT; address/response "
        "boundary and framing mismatches UNSAT; weakened-rule controls SAT. "
        f"Twig source SHA-256 {EXPECTED_TWIG_SHA256}."
    )


if __name__ == "__main__":
    main()
