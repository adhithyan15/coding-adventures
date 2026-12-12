"""Independent P-256 field multiplication oracle and bounded corpus checker."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from pathlib import Path
from typing import Any

CORPUS = Path(__file__).with_name("cases.json")
MAX_FIXTURE_BYTES = 16_384
FIXTURE_SHA256 = "a30c8dd2578e6e0d50ac260d3d7f650a202777efe4e1e7823894af844990a8ee"
P = int("ffffffff00000001000000000000000000000000ffffffffffffffffffffffff", 16)
R = 1 << 256
MASK = R - 1
B = 1 << 64
LIMB_MASK = B - 1
DOMAIN = b"coding-adventures/TLS-F04e/P256-mul/v1"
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
OVERLAP = {
    "shared_values": ["0", "1", "p-2", "p-1"],
    "ordered_pairs": 16,
    "family_memberships": 169,
    "distinct_pairs": 153,
}
MUTATION_NAMES = [
    "drop-high-product-limb",
    "lose-reducer-257th-bit",
    "omit-conditional-subtraction",
    "truncate-mac-carry-to-one-bit",
    "greater-equal-to-strict-greater",
]


def unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    values: dict[str, Any] = {}
    for key, value in pairs:
        if key in values:
            raise ValueError(f"duplicate JSON key: {key}")
        values[key] = value
    return values


def load_fixture(path: Path) -> dict[str, Any]:
    # Read one byte beyond the bound so oversized inputs are rejected before
    # hashing, UTF-8 decoding, JSON parsing, or any arithmetic value parsing.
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
    if text == "p-1":
        return P - 1
    if text == "p-2":
        return P - 2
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


def multiply_oracle(a: int, b: int) -> tuple[int, int]:
    """Derive quotient and remainder directly with Python's unbounded integers."""
    need(0 <= a < P and 0 <= b < P, "multiplication operands must be canonical")
    return divmod(a * b, P)


def add_mod(a: int, b: int) -> int:
    total = a + b
    return total - P if total >= P else total


def multiply_double_add(a: int, b: int) -> int:
    """Independent modular checker: 256 rounds of conditional double-and-add."""
    result, doubled = 0, a
    for bit in range(256):
        if (b >> bit) & 1:
            result = add_mod(result, doubled)
        doubled = add_mod(doubled, doubled)
    return result


def check_product(a: int, b: int, label: str) -> tuple[int, int]:
    quotient, remainder = multiply_oracle(a, b)
    compare_pinned(remainder, multiply_double_add(a, b), f"{label}: double-and-add")
    need(a * b == quotient * P + remainder, f"{label}: Euclidean reconstruction failed")
    need(
        0 <= remainder < P and 0 <= quotient < P,
        f"{label}: quotient/remainder range failed",
    )
    return quotient, remainder


def reducer_step(r: int, bit: int) -> tuple[int, int]:
    need(0 <= r < P and bit in (0, 1), "invalid reducer state")
    value = 2 * r + bit
    quotient = int(value >= P)
    result = value - quotient * P
    need(
        value == quotient * P + result and 0 <= result < P,
        "reducer step identity failed",
    )
    return quotient, result


def reducer_prefix_511(value: int) -> tuple[int, int]:
    need(0 <= value < 1 << 512, "wide product must fit eight limbs")
    remainder = 0
    for bit_index in range(511, 0, -1):
        bit = (value >> bit_index) & 1
        _, remainder = reducer_step(remainder, bit)
    return remainder, value & 1


def reduce_512(value: int) -> int:
    remainder, bit = reducer_prefix_511(value)
    _, remainder = reducer_step(remainder, bit)
    return remainder


def schoolbook_product(a: int, b: int, truncate_carry: bool = False) -> tuple[int, int]:
    """Four-by-four limb MAC model; optional mutant truncates carry to one bit."""
    left = [(a >> (64 * i)) & LIMB_MASK for i in range(4)]
    right = [(b >> (64 * i)) & LIMB_MASK for i in range(4)]
    limbs = [0] * 8
    first_carry = 0
    for i in range(4):
        need(limbs[i + 4] == 0, "schoolbook row carry slot must start empty")
        carry = 0
        for j in range(4):
            total = left[i] * right[j] + limbs[i + j] + carry
            need(total <= B * B - 1, "single-limb MAC bound exceeded")
            limbs[i + j] = total & LIMB_MASK
            carry = total >> 64
            if i == 0 and j == 0:
                first_carry = carry
            if truncate_carry:
                carry &= 1
        limbs[i + 4] = carry
    product = sum(limb << (64 * index) for index, limb in enumerate(limbs))
    return product, first_carry


def compare_pinned(expected: int | str, observed: int | str, label: str) -> None:
    if expected != observed:
        raise AssertionError(f"{label}: expected {expected!r}, observed {observed!r}")


def detect_mutation(name: str, expected: int, observed: int) -> None:
    try:
        compare_pinned(expected, observed, name)
    except AssertionError:
        return
    raise AssertionError(f"{name}: mutant matched the pinned expected output")


def digest_rows(rows: list[str]) -> dict[str, Any]:
    body = "".join(row + "\n" for row in rows).encode("ascii")
    return {"count": len(rows), "sha256": hashlib.sha256(body).hexdigest()}


def family_pairs(
    arithmetic: dict[str, Any],
) -> tuple[list[tuple[int, int, tuple[str, ...]]], int]:
    need(arithmetic.get("families") == FAMILIES, "boundary family mismatch")
    pairs: dict[tuple[int, int], list[str]] = {}
    memberships = 0
    for family in ("E", "L"):
        values = [parse_value(item) for item in FAMILIES[family]]
        need(all(0 <= value < P for value in values), "boundary value outside field")
        for a in values:
            for b in values:
                pairs.setdefault((a, b), []).append(family)
                memberships += 1
    need(arithmetic.get("overlap") == OVERLAP, "boundary overlap accounting mismatch")
    need(memberships == 169 and len(pairs) == 153, "derived boundary counts mismatch")
    return [(a, b, tuple(labels)) for (a, b), labels in pairs.items()], memberships


def sample_value(i: int, j: int) -> int:
    for retry in range(1 << 32):
        digest = hashlib.sha256(
            DOMAIN
            + b"\x00"
            + i.to_bytes(4, "big")
            + bytes([j])
            + retry.to_bytes(4, "big")
        ).digest()
        value = int.from_bytes(digest, "big")
        if value < P:
            return value
    raise RuntimeError(f"SHA-256 retry exhaustion at sample {i}, operand {j}")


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
            "anchors",
            "mutation_controls",
            "receipts",
        },
        "fixture fields mismatch",
    )
    need(fixture.get("schema") == "tls-p256-field-mul-v1", "fixture schema mismatch")
    need(
        fixture.get("contract") == "code/specs/tls-p256-field-mul.md",
        "contract path mismatch",
    )
    need(fixture.get("modulus_hex") == f"{P:064x}", "modulus mismatch")
    need(
        fixture.get("encoding")
        == "canonical field values and expected field outputs are 32-byte big-endian lowercase hex",
        "encoding mismatch",
    )
    provenance = fixture.get("provenance")
    need(
        type(provenance) is dict
        and all(
            type(provenance.get(k)) is bool
            for k in (
                "published_multiply_known_answer_vectors_claimed",
                "generated_values_are_standardized_vectors",
            )
        ),
        "provenance flags must be JSON booleans",
    )
    need(
        provenance
        == {
            "parameter_source": "NIST SP 800-186 section 3.2.1.3",
            "published_multiply_known_answer_vectors_claimed": False,
            "generated_values_are_standardized_vectors": False,
        },
        "provenance mismatch",
    )

    arithmetic = fixture.get("arithmetic")
    need(
        type(arithmetic) is dict and arithmetic.get("operation") == "mul_p",
        "operation mismatch",
    )
    need(arithmetic.get("family_order") == ["E", "L"], "family order mismatch")
    need(
        arithmetic.get("pair_order")
        == "row-major: left operand outermost, right operand innermost; E precedes L",
        "pair order mismatch",
    )
    samples = arithmetic.get("samples")
    need(
        type(samples) is dict and samples.get("generator") == "sha256-counter-v1",
        "sample generator mismatch",
    )
    need(
        samples.get("domain_utf8") == DOMAIN.decode("ascii")
        and samples.get("pair_count") == 4096,
        "sample domain/count mismatch",
    )
    need(
        samples.get("sample_indices")
        == "i=0..4095 inclusive; for each i, j=0 then j=1",
        "sample index range mismatch",
    )
    need(
        samples.get("derivation")
        == "SHA256(domain_utf8 || 00 || u32_be(i) || u8(j) || u32_be(k)); interpret digest big-endian and accept iff digest < p; retry k from 0 through 2^32-1",
        "sample derivation mismatch",
    )
    need(
        samples.get("pair_order")
        == "i ascending, then j ascending; left operand is j=0 and right operand is j=1",
        "sample pair order mismatch",
    )
    need(
        samples.get("seed_or_nonce")
        == "none; domain and counters fully specify the stream",
        "unexpected sample seed",
    )

    pairs, memberships = family_pairs(arithmetic)
    boundary_inputs: list[str] = []
    boundary_outputs: list[str] = []
    for a, b, labels in pairs:
        quotient, result = check_product(a, b, "boundary")
        boundary_inputs.append(f"{hex32(a)},{hex32(b)}")
        boundary_outputs.append(
            f"{hex32(a)},{hex32(b)},{hex32(quotient)},{hex32(result)},{'|'.join(labels)}"
        )

    samples_pairs = [(sample_value(i, 0), sample_value(i, 1)) for i in range(4096)]
    sample_inputs: list[str] = []
    sample_outputs: list[str] = []
    for i, (a, b) in enumerate(samples_pairs):
        quotient, result = check_product(a, b, f"sample {i}")
        sample_inputs.append(f"{i},{hex32(a)},{hex32(b)}")
        sample_outputs.append(
            f"{i},{hex32(a)},{hex32(b)},{hex32(quotient)},{hex32(result)}"
        )

    anchor_rows = validate_anchors(fixture.get("anchors"))
    mutation_count = validate_mutations(fixture.get("mutation_controls"))
    return {
        "family_memberships": memberships,
        "distinct_boundary_pairs": len(pairs),
        "boundary_inputs": digest_rows(boundary_inputs),
        "boundary_outputs": digest_rows(boundary_outputs),
        "sample_inputs": digest_rows(sample_inputs),
        "sample_outputs": digest_rows(sample_outputs),
        "anchors": digest_rows(anchor_rows),
        "mutation_controls": {"oracle": mutation_count, "candidate_output": 0},
    }


def validate_anchors(anchors: Any) -> list[str]:
    need(
        type(anchors) is list and len(anchors) == 3, "three algebraic anchors required"
    )
    definitions = [
        ("zero-times-p-minus-one", 0, P - 1),
        ("one-times-p-minus-one", 1, P - 1),
        ("p-minus-one-square", P - 1, P - 1),
    ]
    rows = []
    for anchor, (expected_id, a, b) in zip(anchors, definitions, strict=True):
        need(
            type(anchor) is dict
            and set(anchor) == {"id", "a", "b", "quotient", "result"}
            and anchor.get("id") == expected_id,
            "anchor schema or ID mismatch",
        )
        got_a, got_b = (
            parse_hex32(anchor.get("a"), f"{expected_id}.a"),
            parse_hex32(anchor.get("b"), f"{expected_id}.b"),
        )
        need((got_a, got_b) == (a, b), f"{expected_id}: anchor operands mismatch")
        quotient, result = check_product(a, b, expected_id)
        compare_pinned(
            hex32(quotient), anchor.get("quotient"), f"{expected_id}.quotient"
        )
        compare_pinned(hex32(result), anchor.get("result"), f"{expected_id}.result")
        rows.append(
            f"{expected_id},{hex32(a)},{hex32(b)},{hex32(quotient)},{hex32(result)}"
        )
    return rows


def validate_mutations(manifest: Any) -> int:
    need(type(manifest) is dict, "mutation manifest missing")
    need(
        set(manifest) == {"oracle", "candidate_output", "witnesses"},
        "mutation fields mismatch",
    )
    need(manifest.get("oracle") == MUTATION_NAMES, "oracle mutation names mismatch")
    need(
        manifest.get("candidate_output") == [],
        "candidate mutation controls are out of scope",
    )
    witnesses = manifest.get("witnesses")
    need(
        type(witnesses) is list and len(witnesses) == len(MUTATION_NAMES),
        "mutation witness count mismatch",
    )
    need(
        [w.get("id") for w in witnesses if type(w) is dict] == MUTATION_NAMES,
        "mutation witness order mismatch",
    )
    by_id = {w["id"]: w for w in witnesses}
    product_fields = {"id", "a", "b", "expected_result", "mutant_result"}
    step_fields = {
        "id",
        "reducer_r",
        "bit",
        "expected_step_result",
        "mutant_step_result",
    }
    product_step_fields = step_fields | {"a", "b"}
    need(
        set(by_id[MUTATION_NAMES[0]]) == product_fields,
        "high-limb witness fields mismatch",
    )
    need(
        set(by_id[MUTATION_NAMES[1]]) == product_step_fields,
        "top-bit witness fields mismatch",
    )
    need(
        set(by_id[MUTATION_NAMES[2]]) == product_step_fields,
        "conditional-subtract witness fields mismatch",
    )
    need(set(by_id[MUTATION_NAMES[3]]) == product_fields, "MAC witness fields mismatch")
    need(
        set(by_id[MUTATION_NAMES[4]]) == step_fields,
        "equality-step witness fields mismatch",
    )
    run_product_limb_mutation(by_id["drop-high-product-limb"])
    run_reducer_mutation(by_id["lose-reducer-257th-bit"], "lose-reducer-257th-bit")
    run_reducer_mutation(
        by_id["omit-conditional-subtraction"], "omit-conditional-subtraction"
    )
    run_mac_mutation(by_id["truncate-mac-carry-to-one-bit"])
    run_reducer_mutation(
        by_id["greater-equal-to-strict-greater"], "greater-equal-to-strict-greater"
    )
    return len(MUTATION_NAMES)


def run_product_limb_mutation(witness: dict[str, Any]) -> None:
    a = parse_hex32(witness.get("a"), "drop-high-product-limb.a")
    b = parse_hex32(witness.get("b"), "drop-high-product-limb.b")
    need((a, b) == (P - 1, 2), "high-limb witness operands mismatch")
    _, expected = check_product(a, b, "drop-high-product-limb")
    product, _ = schoolbook_product(a, b)
    need(product == a * b, "full product model disagrees with mathematical product")
    need(product == 2 * P - 2 and product > R, "high-limb witness bound mismatch")
    need(product >> 256 != 0, "high product limb must be nonzero")
    mutant = product & MASK
    need(mutant < P, "low product limb must already be a field-range witness")
    compare_pinned(
        hex32(expected),
        witness.get("expected_result"),
        "drop-high-product-limb.expected",
    )
    compare_pinned(
        hex32(mutant), witness.get("mutant_result"), "drop-high-product-limb.mutant"
    )
    detect_mutation("drop-high-product-limb", expected, mutant)


def run_reducer_mutation(witness: dict[str, Any], name: str) -> None:
    if name == "greater-equal-to-strict-greater":
        r = parse_hex32(witness.get("reducer_r"), f"{name}.reducer_r")
        bit = witness.get("bit")
        need((r, bit) == ((P - 1) // 2, 1), "internal equality-step witness mismatch")
        _, expected = reducer_step(r, bit)
        u = 2 * r + bit
        mutant = u - P if u > P else u
    else:
        a = parse_hex32(witness.get("a"), f"{name}.a")
        b = parse_hex32(witness.get("b"), f"{name}.b")
        required_operands = (
            (P - 1, 2) if name == "lose-reducer-257th-bit" else (P - 1, P - 1)
        )
        need((a, b) == required_operands, f"{name}: product witness operands mismatch")
        product = a * b
        r, bit = reducer_prefix_511(product)
        compare_pinned(hex32(r), witness.get("reducer_r"), f"{name}.reached_r")
        compare_pinned(bit, witness.get("bit"), f"{name}.reached_bit")
        _, expected = reducer_step(r, bit)
        _, oracle_result = check_product(a, b, f"{name}: independent product")
        compare_pinned(oracle_result, expected, f"{name}: final normal reducer step")
        compare_pinned(oracle_result, reduce_512(product), f"{name}: complete reducer")
        if name == "lose-reducer-257th-bit":
            u = 2 * r + bit
            low = u & MASK
            mutant = low - P if low >= P else low
        else:
            mutant = 2 * r + bit
    need(type(bit) is int and bit in (0, 1), f"{name}: bit must be integer 0 or 1")
    compare_pinned(
        hex32(expected), witness.get("expected_step_result"), f"{name}.expected"
    )
    compare_pinned(hex32(mutant), witness.get("mutant_step_result"), f"{name}.mutant")
    detect_mutation(name, expected, mutant)


def run_mac_mutation(witness: dict[str, Any]) -> None:
    a = parse_hex32(witness.get("a"), "truncate-mac-carry.a")
    b = parse_hex32(witness.get("b"), "truncate-mac-carry.b")
    need((a, b) == (P - 1, P - 1), "MAC carry witness operands mismatch")
    _, expected = check_product(a, b, "truncate-mac-carry")
    correct_product, first_carry = schoolbook_product(a, b)
    mutant_product, _ = schoolbook_product(a, b, truncate_carry=True)
    need(correct_product == a * b, "schoolbook model disagrees with product")
    need(first_carry == B - 4, "first-cell carry witness mismatch")
    mutant = reduce_512(mutant_product)
    _, expected_mutant = divmod(mutant_product, P)
    compare_pinned(expected_mutant, mutant, "truncated-carry product reducer")
    compare_pinned(
        hex32(expected), witness.get("expected_result"), "truncate-mac-carry.expected"
    )
    compare_pinned(
        hex32(mutant), witness.get("mutant_result"), "truncate-mac-carry.mutant"
    )
    detect_mutation("truncate-mac-carry-to-one-bit", expected, mutant)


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
    print("TLS-F04e oracle: arithmetic, sample, anchor, and mutation checks passed")
    print(json.dumps(receipts, sort_keys=True, separators=(",", ":")))


if __name__ == "__main__":
    main()
