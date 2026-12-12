"""Independent P-256 field square/inverse oracle and bounded corpus checker."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from pathlib import Path
from typing import Any

CORPUS = Path(__file__).with_name("cases.json")
MAX_FIXTURE_BYTES = 16_384
FIXTURE_SHA256 = "be8435f99b622554a9369522944975a9d8e0cbb0056dc4dba67eec9c9d6c3051"
P = int("ffffffff00000001000000000000000000000000ffffffffffffffffffffffff", 16)
R = 1 << 256
EXPONENT = P - 2
DOMAIN = b"coding-adventures/TLS-F04h/P256-square-invert/v1"
FAMILIES = {
    "E": ["0", "1", "2", "p-2", "p-1"],
    "L": [
        "0",
        "1",
        "2^64-1",
        "2^64",
        "2^128-1",
        "2^128",
        "2^192-1",
        "2^192",
        "2^224-1",
        "2^224",
        "p-2",
        "p-1",
    ],
}
MUTATION_NAMES = [
    "identity-square-path",
    "accept-zero-inverse",
    "p-minus-three-exponent",
]
ZERO_ERROR = "zero_field_element"


def unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    values: dict[str, Any] = {}
    for key, value in pairs:
        if key in values:
            raise ValueError(f"duplicate JSON key: {key}")
        values[key] = value
    return values


def load_fixture(path: Path) -> dict[str, Any]:
    # Reject oversized or changed fixtures before decoding or arithmetic parse.
    with path.open("rb") as fixture_file:
        raw = fixture_file.read(MAX_FIXTURE_BYTES + 1)
    need(len(raw) <= MAX_FIXTURE_BYTES, "fixture exceeds the 16 KiB byte limit")
    need(
        hashlib.sha256(raw).hexdigest() == FIXTURE_SHA256,
        "fixture SHA-256 does not match the independently pinned corpus",
    )
    value = json.loads(
        raw.decode("utf-8"), object_pairs_hook=unique_object
    )
    if type(value) is not dict:
        raise ValueError("fixture root must be an object")
    return value


def need(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def parse_value(text: str) -> int:
    constants = {"p-2": P - 2, "p-1": P - 1}
    if text in constants:
        return constants[text]
    if text.startswith("2^") and text.endswith("-1"):
        return (1 << int(text[2:-2])) - 1
    if text.startswith("2^"):
        return 1 << int(text[2:])
    return int(text, 10)


def parse_hex32(value: Any, label: str) -> int:
    need(
        type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value) is not None,
        f"{label}: expected canonical lowercase 32-byte hex",
    )
    return int(value, 16)


def hex32(value: int) -> str:
    need(0 <= value < R, "value does not fit canonical 32-byte hex")
    return value.to_bytes(32, "big").hex()


def compare_pinned(expected: int | str, observed: int | str, label: str) -> None:
    if expected != observed:
        raise AssertionError(
            f"{label}: expected pinned {expected!r}, observed {observed!r}"
        )


def detect_mutation(name: str, expected: int | str, observed: int | str) -> None:
    try:
        compare_pinned(expected, observed, name)
    except AssertionError:
        return
    raise AssertionError(f"{name}: mutated output matched pinned expectation")


def digest_rows(rows: list[str]) -> dict[str, Any]:
    body = "".join(row + "\n" for row in rows).encode("ascii")
    return {"count": len(rows), "sha256": hashlib.sha256(body).hexdigest()}


def normalized_values(inverse: bool) -> tuple[list[tuple[int, tuple[str, ...]]], int]:
    labels: dict[int, list[str]] = {}
    memberships = 0
    for family in ("E", "L"):
        for text in FAMILIES[family]:
            value = parse_value(text)
            if inverse and value == 0:
                continue
            labels.setdefault(value, []).append(family)
            memberships += 1
    return [(value, tuple(families)) for value, families in labels.items()], memberships


def square_oracle(value: int) -> tuple[int, int]:
    need(0 <= value < P, "square input must be canonical")
    quotient, result = divmod(value * value, P)
    need(value * value == quotient * P + result, "square reconstruction failed")
    need(0 <= result < P and 0 <= quotient < P, "square quotient/result range failed")
    return quotient, result


def inverse_oracle(value: int) -> int:
    need(1 <= value < P, "inverse input must be nonzero and canonical")
    result = pow(value, EXPONENT, P)
    need(0 <= result < P, "inverse result is not canonical")
    need((value * result) % P == 1, "inverse product identity failed")
    return result


def inverse_recurrence(value: int) -> int:
    """Fixed 256-bit left-to-right recurrence for public exponent p-2."""
    result = 1
    for bit_index in range(255, -1, -1):
        result = (result * result) % P
        if (EXPONENT >> bit_index) & 1:
            result = (result * value) % P
        need(0 <= result < P, "inverse recurrence left canonical field")
    return result


def sample_value(index: int) -> int:
    for retry in range(1 << 32):
        digest = hashlib.sha256(
            DOMAIN
            + b"\x00"
            + index.to_bytes(4, "big")
            + b"\x00"
            + retry.to_bytes(4, "big")
        ).digest()
        value = int.from_bytes(digest, "big")
        if 1 <= value < P:
            return value
    raise RuntimeError(f"SHA-256 retry exhaustion at sample {index}")


def validate_fixture(fixture: dict[str, Any]) -> dict[str, Any]:
    need(
        set(fixture)
        == {
            "schema",
            "contract",
            "provenance",
            "modulus_hex",
            "encoding",
            "arithmetic",
            "mutation_controls",
            "receipts",
        },
        "fixture fields mismatch",
    )
    need(fixture.get("schema") == "tls-p256-field-square-inverse-v1", "schema mismatch")
    need(
        fixture.get("contract") == "code/specs/tls-p256-field-square-inverse.md",
        "contract mismatch",
    )
    need(fixture.get("modulus_hex") == f"{P:064x}", "modulus mismatch")
    need(
        fixture.get("encoding")
        == "canonical field values and outputs are 32-byte big-endian lowercase hex",
        "encoding mismatch",
    )
    provenance = fixture.get("provenance")
    need(
        type(provenance) is dict
        and type(
            provenance.get("published_square_inverse_known_answer_vectors_claimed")
        )
        is bool
        and type(provenance.get("generated_values_are_standardized_vectors")) is bool,
        "provenance flags must be JSON booleans",
    )
    need(
        provenance
        == {
            "parameter_source": "NIST SP 800-186 section 3.2.1.3",
            "published_square_inverse_known_answer_vectors_claimed": False,
            "generated_values_are_standardized_vectors": False,
        },
        "provenance mismatch",
    )

    arithmetic = fixture.get("arithmetic")
    need(
        type(arithmetic) is dict
        and arithmetic.get("operations") == ["square", "inverse"],
        "operation list mismatch",
    )
    need(
        arithmetic.get("family_order") == ["E", "L"]
        and arithmetic.get("families") == FAMILIES,
        "boundary families mismatch",
    )
    need(arithmetic.get("zero_error") == ZERO_ERROR, "zero inverse error mismatch")
    need(
        arithmetic.get("inverse_exponent_hex") == f"{EXPONENT:064x}",
        "inverse exponent mismatch",
    )
    need(
        arithmetic.get("inverse_exponent_bits") == 256
        and arithmetic.get("inverse_exponent_one_bits") == 128,
        "inverse exponent bounds mismatch",
    )
    need(
        EXPONENT.bit_length() == 256 and EXPONENT.bit_count() == 128,
        "derived inverse exponent bounds mismatch",
    )
    square_values, square_memberships = normalized_values(inverse=False)
    inverse_values, inverse_memberships = normalized_values(inverse=True)
    need(
        arithmetic.get("square_accounting")
        == {
            "family_memberships": 17,
            "distinct_inputs": 13,
            "overlap_values": ["0", "1", "p-2", "p-1"],
        },
        "square family accounting mismatch",
    )
    need(
        arithmetic.get("inverse_accounting")
        == {
            "nonzero_family_memberships": 15,
            "distinct_nonzero_inputs": 12,
            "zero_rejection_cases": 1,
            "overlap_values": ["1", "p-2", "p-1"],
        },
        "inverse family accounting mismatch",
    )
    need(
        len(square_values) == 13 and square_memberships == 17,
        "derived square counts mismatch",
    )
    need(
        len(inverse_values) == 12 and inverse_memberships == 15,
        "derived inverse counts mismatch",
    )

    samples = arithmetic.get("samples")
    need(
        type(samples) is dict and samples.get("generator") == "sha256-counter-v1",
        "sample generator mismatch",
    )
    need(
        samples.get("domain_utf8") == DOMAIN.decode("ascii")
        and samples.get("sample_count") == 4096,
        "sample domain/count mismatch",
    )
    need(
        samples.get("sample_indices") == "i=0..4095 inclusive; one value per i; j=0",
        "sample index range mismatch",
    )
    need(
        samples.get("derivation")
        == "SHA256(domain_utf8 || 00 || u32_be(i) || u8(0) || u32_be(k)); interpret digest big-endian and accept iff 1 <= digest < p; retry k from 0 through 2^32-1",
        "sample derivation mismatch",
    )
    need(
        samples.get("seed_or_nonce")
        == "none; domain and counters fully specify the stream",
        "unexpected sample seed",
    )

    square_inputs = [
        f"{hex32(value)},{'|'.join(labels)}" for value, labels in square_values
    ]
    square_outputs = []
    for value, labels in square_values:
        quotient, result = square_oracle(value)
        square_outputs.append(
            f"{hex32(value)},{hex32(quotient)},{hex32(result)},{'|'.join(labels)}"
        )

    zero_hex = hex32(0)
    inverse_inputs = [
        f"{hex32(value)},{'|'.join(labels)}" for value, labels in inverse_values
    ]
    inverse_inputs.append(f"{zero_hex},")
    inverse_outputs = []
    for value, labels in inverse_values:
        result = inverse_oracle(value)
        compare_pinned(result, inverse_recurrence(value), "inverse exponent recurrence")
        inverse_outputs.append(f"{hex32(value)},{hex32(result)},{'|'.join(labels)}")
    inverse_outputs.append(f"{zero_hex},error:{ZERO_ERROR},")

    sample_values = [sample_value(index) for index in range(4096)]
    sample_inputs = [
        f"{index},{hex32(value)}" for index, value in enumerate(sample_values)
    ]
    sample_square_outputs = []
    sample_inverse_outputs = []
    for index, value in enumerate(sample_values):
        quotient, square = square_oracle(value)
        inverse = inverse_oracle(value)
        compare_pinned(
            inverse, inverse_recurrence(value), f"sample {index} inverse recurrence"
        )
        sample_square_outputs.append(
            f"{index},{hex32(value)},{hex32(quotient)},{hex32(square)}"
        )
        sample_inverse_outputs.append(f"{index},{hex32(value)},{hex32(inverse)}")

    mutation_rows = validate_mutations(fixture.get("mutation_controls"))
    return {
        "square_family_memberships": square_memberships,
        "square_distinct_inputs": len(square_values),
        "inverse_nonzero_family_memberships": inverse_memberships,
        "inverse_distinct_nonzero_inputs": len(inverse_values),
        "inverse_zero_rejection_cases": 1,
        "square_boundary_inputs": digest_rows(square_inputs),
        "square_boundary_outputs": digest_rows(square_outputs),
        "inverse_boundary_inputs": digest_rows(inverse_inputs),
        "inverse_boundary_outputs": digest_rows(inverse_outputs),
        "sample_inputs": digest_rows(sample_inputs),
        "sample_square_outputs": digest_rows(sample_square_outputs),
        "sample_inverse_outputs": digest_rows(sample_inverse_outputs),
        "mutation_controls": digest_rows(mutation_rows),
        "mutation_count": {"oracle": len(MUTATION_NAMES), "candidate_output": 0},
    }


def validate_mutations(manifest: Any) -> list[str]:
    need(
        type(manifest) is dict
        and set(manifest) == {"oracle", "candidate_output", "witnesses"},
        "mutation manifest mismatch",
    )
    need(manifest.get("oracle") == MUTATION_NAMES, "oracle mutation names mismatch")
    need(manifest.get("candidate_output") == [], "candidate mutations are out of scope")
    witnesses = manifest.get("witnesses")
    need(
        type(witnesses) is list and len(witnesses) == 3,
        "mutation witness count mismatch",
    )
    need(
        [w.get("id") for w in witnesses if type(w) is dict] == MUTATION_NAMES,
        "mutation witness order mismatch",
    )
    by_id = {w["id"]: w for w in witnesses}
    expected_fields = {
        "identity-square-path": {
            "id",
            "operation",
            "a",
            "expected_result",
            "mutant_result",
        },
        "accept-zero-inverse": {
            "id",
            "operation",
            "a",
            "expected_error",
            "mutant_result",
        },
        "p-minus-three-exponent": {
            "id",
            "operation",
            "a",
            "expected_result",
            "mutant_result",
        },
    }
    for name, fields in expected_fields.items():
        need(set(by_id[name]) == fields, f"{name}: witness fields mismatch")

    square = by_id["identity-square-path"]
    square_input = parse_hex32(square["a"], "square mutant input")
    need(
        square["operation"] == "square" and square_input == 2,
        "identity square witness mismatch",
    )
    _, expected_square = square_oracle(square_input)
    mutant_square = square_input
    compare_pinned(
        hex32(expected_square), square["expected_result"], "identity square expected"
    )
    compare_pinned(
        hex32(mutant_square), square["mutant_result"], "identity square mutant"
    )
    detect_mutation("identity-square-path", expected_square, mutant_square)

    zero = by_id["accept-zero-inverse"]
    need(
        zero["operation"] == "inverse"
        and parse_hex32(zero["a"], "zero inverse input") == 0,
        "zero inverse witness mismatch",
    )
    need(zero["expected_error"] == ZERO_ERROR, "zero inverse semantic error mismatch")
    mutant_zero = pow(0, EXPONENT, P)
    compare_pinned(
        hex32(mutant_zero), zero["mutant_result"], "accept-zero-inverse mutant"
    )
    detect_mutation(
        "accept-zero-inverse",
        f"error:{ZERO_ERROR}",
        f"value:{hex32(mutant_zero)}",
    )

    exponent = by_id["p-minus-three-exponent"]
    need(
        exponent["operation"] == "inverse"
        and parse_hex32(exponent["a"], "exponent mutant input") == 2,
        "p-3 witness mismatch",
    )
    expected_inverse = inverse_oracle(2)
    mutant_inverse = pow(2, P - 3, P)
    compare_pinned(
        hex32(expected_inverse), exponent["expected_result"], "p-2 inverse output"
    )
    compare_pinned(
        hex32(mutant_inverse), exponent["mutant_result"], "p-3 inverse mutant"
    )
    detect_mutation("p-minus-three-exponent", expected_inverse, mutant_inverse)

    return [
        f"identity-square-path,2,{hex32(expected_square)},{hex32(mutant_square)}",
        f"accept-zero-inverse,{hex32(0)},error:{ZERO_ERROR},value:{hex32(mutant_zero)}",
        f"p-minus-three-exponent,2,{hex32(expected_inverse)},{hex32(mutant_inverse)}",
    ]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", type=Path, default=CORPUS)
    parser.add_argument("--check", action="store_true", help="check pinned receipts")
    parser.add_argument("--print-receipts", action="store_true")
    args = parser.parse_args()
    fixture = load_fixture(args.fixture)
    receipts = validate_fixture(fixture)
    if args.print_receipts:
        print(json.dumps(receipts, sort_keys=True, indent=2))
        return
    expected = {
        "receipt_format": "SHA-256 over ordered ASCII rows, each terminated by LF; exact row fields are documented in README.md",
        **receipts,
    }
    need(fixture.get("receipts") == expected, "pinned receipt mismatch")
    print("TLS-F04h oracle: square, inverse, sample, and mutation checks passed")
    print(json.dumps(receipts, sort_keys=True, separators=(",", ":")))


if __name__ == "__main__":
    main()
