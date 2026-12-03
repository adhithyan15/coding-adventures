"""Independent P-256 field add/subtract oracle and compact corpus receipts."""

from __future__ import annotations

import argparse
import copy
import hashlib
import json
import tempfile
from pathlib import Path
from typing import Any

CORPUS = Path(__file__).with_name("cases.json")
MAX_FIXTURE_BYTES = 16 * 1024
P = int("ffffffff00000001000000000000000000000000ffffffffffffffffffffffff", 16)
R = 1 << 256
MASK = R - 1
DOMAIN = b"coding-adventures/TLS-F04a/P256-add-sub/v1"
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
COVERAGE_TAGS = {
    "add-p-minus-one-plus-one": ["p-1", "1"],
    "add-one-plus-p-minus-one": ["1", "p-1"],
    "add-p-minus-one-plus-p-minus-one": ["p-1", "p-1"],
    "sub-zero-minus-one": ["0", "1"],
    "sub-one-minus-two": ["1", "2"],
    "sub-p-minus-one-minus-zero": ["p-1", "0"],
    "add-carry-limb-k1": ["2^64-1", "1"],
    "add-carry-limb-k2": ["2^128-1", "1"],
    "add-carry-limb-k3": ["2^192-1", "1"],
    "sub-borrow-limb-k1": ["2^64", "1"],
    "sub-borrow-limb-k2": ["2^128", "1"],
    "sub-borrow-limb-k3": ["2^192", "1"],
}
ARITHMETIC_ANCHORS = [
    {
        "id": "discarded-top-carry",
        "operation": "add",
        "a": "p-1",
        "b": "p-1",
        "expected": "p-2",
    },
    {
        "id": "greater-than-instead-of-greater-or-equal",
        "operation": "add",
        "a": "p-1",
        "b": "1",
        "expected": "0",
    },
    {
        "id": "missing-subtraction-correction",
        "operation": "sub",
        "a": "0",
        "b": "1",
        "expected": "p-1",
    },
    {
        "id": "reversed-borrow-no-borrow",
        "operation": "sub",
        "a": "p-1",
        "b": "0",
        "expected": "p-1",
    },
]
ORACLE_MUTATIONS = [
    "wrong-endian-conversion",
    "dropped-leading-zero-octet",
    "decode-accepts-p-or-larger",
    "decode-rejects-p-minus-one",
    "discarded-top-carry",
    "greater-than-instead-of-greater-or-equal",
    "missing-subtraction-correction",
    "reversed-borrow-no-borrow",
]
CODEC_CASES = [
    {"id": "decode-zero", "kind": "decode", "input_hex": "00" * 32, "expected": "0"},
    {
        "id": "decode-one",
        "kind": "decode",
        "input_hex": "00" * 31 + "01",
        "expected": "1",
    },
    {
        "id": "decode-p-minus-one",
        "kind": "decode",
        "input_hex": f"{P - 1:064x}",
        "expected": "p-1",
    },
    {
        "id": "decode-p",
        "kind": "decode-reject",
        "input_hex": f"{P:064x}",
        "error": "noncanonical_field_integer",
    },
    {
        "id": "decode-p-plus-one",
        "kind": "decode-reject",
        "input_hex": f"{P + 1:064x}",
        "error": "noncanonical_field_integer",
    },
    {
        "id": "decode-maximum",
        "kind": "decode-reject",
        "input_hex": "ff" * 32,
        "error": "noncanonical_field_integer",
    },
    {
        "id": "decode-length-zero",
        "kind": "decode-reject",
        "input_hex": "",
        "error": "wrong_length",
    },
    {
        "id": "decode-length-31",
        "kind": "decode-reject",
        "input_hex": "00" * 31,
        "error": "wrong_length",
    },
    {
        "id": "decode-length-33",
        "kind": "decode-reject",
        "input_hex": "00" * 33,
        "error": "wrong_length",
    },
    {"id": "encode-zero", "kind": "encode", "value": "0", "expected_hex": "00" * 32},
    {
        "id": "encode-one",
        "kind": "encode",
        "value": "1",
        "expected_hex": "00" * 31 + "01",
    },
    {
        "id": "encode-p-minus-one",
        "kind": "encode",
        "value": "p-1",
        "expected_hex": f"{P - 1:064x}",
    },
]


def unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def load_fixture(path: Path) -> dict[str, Any]:
    try:
        with path.open("rb") as fixture_file:
            raw = fixture_file.read(MAX_FIXTURE_BYTES + 1)
        if len(raw) > MAX_FIXTURE_BYTES:
            raise ValueError(f"fixture exceeds {MAX_FIXTURE_BYTES}-byte limit")
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_object)
    except (json.JSONDecodeError, UnicodeError) as error:
        raise ValueError(f"invalid fixture JSON: {error}") from error
    if type(value) is not dict:
        raise ValueError("fixture root must be an object")
    return value


def need(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def parse_spec_value(text: str) -> int:
    constants = {"p-2": P - 2, "p-1": P - 1}
    if text in constants:
        return constants[text]
    if text.endswith("-1") and text.startswith("2^"):
        return (1 << int(text[2:-2])) - 1
    if text.startswith("2^"):
        return 1 << int(text[2:])
    return int(text, 10)


def hex32(value: int) -> str:
    need(0 <= value < R, "integer does not fit in 32 bytes")
    return value.to_bytes(32, "big").hex()


def add_oracle(a: int, b: int) -> int:
    """Unbounded-integer mathematical oracle."""
    need(0 <= a < P and 0 <= b < P, "add operands must be canonical")
    return (a + b) % P


def sub_oracle(a: int, b: int) -> int:
    """Unbounded-integer mathematical oracle."""
    need(0 <= a < P and 0 <= b < P, "sub operands must be canonical")
    return (a - b) % P


def add_raw_check(a: int, b: int) -> tuple[int, int, int]:
    """Rebuild and conditionally correct the explicit 256-bit sum."""
    low = (a + b) & MASK
    carry = (a + b) >> 256
    need(
        carry in (0, 1) and a + b == low + carry * R, "add carry reconstruction failed"
    )
    # If carry is set, low + (R-p) is the corrected result; otherwise subtract
    # p only when the low word reaches the canonical boundary.
    if carry:
        corrected = low + (R - P)
    elif low >= P:
        corrected = low - P
    else:
        corrected = low
    need(0 <= corrected < P, "raw add correction is not canonical")
    need(a + b == corrected + (int(a + b >= P) * P), "add field identity failed")
    return corrected, low, carry


def sub_raw_check(a: int, b: int) -> tuple[int, int, int]:
    """Rebuild and conditionally correct the explicit 256-bit difference."""
    low = (a - b) & MASK
    borrow = int(a < b)
    need(a - b == low - borrow * R, "sub borrow reconstruction failed")
    if borrow:
        corrected = (low + P) & MASK
    else:
        corrected = low
    need(0 <= corrected < P, "raw sub correction is not canonical")
    need(a - b == corrected - borrow * P, "sub field identity failed")
    return corrected, low, borrow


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
    raise AssertionError(f"{name}: mutated output matched the pinned expectation")


def sha_rows(rows: list[str]) -> dict[str, Any]:
    payload = "".join(row + "\n" for row in rows).encode("ascii")
    return {"count": len(rows), "sha256": hashlib.sha256(payload).hexdigest()}


def expected_families(spec: dict[str, Any]) -> tuple[list[int], list[int]]:
    families = spec.get("families")
    need(families == FAMILIES, "boundary family definition mismatch")
    e_values = [parse_spec_value(x) for x in families["E"]]
    l_values = [parse_spec_value(x) for x in families["L"]]
    return e_values, l_values


def validate_codec_cases(cases: Any) -> tuple[list[str], list[str]]:
    """Validate the exact named witnesses before deriving their receipt rows."""
    need(
        cases == CODEC_CASES,
        "codec witnesses must match their pinned IDs, bytes, and outcomes",
    )
    inputs: list[str] = []
    outputs: list[str] = []
    allowed_errors = {"wrong_length", "noncanonical_field_integer"}
    for case in cases:
        case_id, kind = case["id"], case["kind"]
        input_hex = case.get("input_hex", "")
        need(
            type(input_hex) is str
            and len(input_hex) % 2 == 0
            and all(char in "0123456789abcdef" for char in input_hex),
            f"{case_id}: invalid input hex",
        )
        raw = bytes.fromhex(input_hex)
        inputs.append(f"{case_id},{kind},{input_hex},{case.get('value', '')}")
        if kind == "decode":
            need(len(raw) == 32, f"{case_id}: valid decode must be 32 bytes")
            value = int.from_bytes(raw, "big")
            need(value < P, f"{case_id}: decoder input is noncanonical")
            compare_pinned(parse_spec_value(case["expected"]), value, case_id)
            outputs.append(f"{case_id},ok,{hex32(value)}")
        elif kind == "decode-reject":
            expected_error = case["error"]
            need(
                expected_error in allowed_errors,
                f"{case_id}: unsupported rejection category",
            )
            observed_error = (
                "wrong_length"
                if len(raw) != 32
                else "noncanonical_field_integer"
                if int.from_bytes(raw, "big") >= P
                else "accepted"
            )
            need(
                observed_error != "accepted",
                f"{case_id}: reject witness is actually canonical",
            )
            compare_pinned(expected_error, observed_error, case_id)
            outputs.append(f"{case_id},error,{observed_error}")
        else:
            value = parse_spec_value(case["value"])
            need(0 <= value < P, f"{case_id}: encode input is not canonical")
            observed = hex32(value)
            compare_pinned(case["expected_hex"], observed, case_id)
            outputs.append(f"{case_id},ok,{observed}")
    return inputs, outputs


def validate_mutation_manifest(mutations: Any) -> list[dict[str, str]]:
    need(type(mutations) is dict, "mutation manifest missing")
    need(mutations.get("oracle") == ORACLE_MUTATIONS, "oracle mutation list mismatch")
    need(
        mutations.get("candidate_output") == [],
        "candidate-output mutations are out of scope",
    )
    need(
        mutations.get("note")
        == "This child validates the oracle only. Candidate output mutations are not applicable and are never reported as oracle controls.",
        "candidate mutation scope mismatch",
    )
    anchors = mutations.get("arithmetic_anchors")
    need(anchors == ARITHMETIC_ANCHORS, "pinned arithmetic mutation anchors mismatch")
    return anchors


def boundary_pairs(
    spec: dict[str, Any],
) -> tuple[list[tuple[int, int, tuple[str, ...]]], int]:
    e_values, l_values = expected_families(spec)
    labels: dict[tuple[int, int], list[str]] = {}
    memberships = 0
    for name, values in (("E", e_values), ("L", l_values)):
        for a in values:
            for b in values:
                labels.setdefault((a, b), []).append(name)
                memberships += 1
    return [(a, b, tuple(names)) for (a, b), names in labels.items()], memberships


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
    raise RuntimeError(f"SHA-256 retry exhaustion for i={i}, j={j}")


def check_fixture(fixture: dict[str, Any]) -> dict[str, Any]:
    need(
        set(fixture)
        == {
            "schema",
            "contract",
            "provenance",
            "modulus_hex",
            "encoding",
            "arithmetic",
            "codec_cases",
            "receipts",
            "mutation_controls",
        },
        "fixture fields mismatch",
    )
    need(fixture.get("schema") == "tls-p256-field-add-sub-v1", "wrong fixture schema")
    need(
        fixture.get("contract") == "code/specs/tls-p256-field-add-sub.md",
        "wrong contract path",
    )
    need(fixture.get("modulus_hex") == f"{P:064x}", "modulus mismatch")
    need(
        fixture.get("encoding")
        == "exactly 32 octets, represented as lowercase hexadecimal without a 0x prefix",
        "encoding convention mismatch",
    )
    provenance = fixture.get("provenance")
    need(
        type(provenance) is dict
        and type(provenance.get("published_add_sub_known_answer_vectors")) is bool
        and type(provenance.get("generated_values_are_standardized_vectors")) is bool,
        "provenance flags must be JSON booleans",
    )
    need(
        provenance
        == {
            "parameter_source": "NIST SP 800-186 section 3.2.1.3",
            "published_add_sub_known_answer_vectors": False,
            "generated_values_are_standardized_vectors": False,
        },
        "provenance mismatch",
    )
    arithmetic = fixture.get("arithmetic")
    need(type(arithmetic) is dict, "arithmetic definition missing")
    need(arithmetic.get("operations") == ["add", "sub"], "operation order mismatch")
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
        "sample stream mismatch",
    )
    need(
        samples.get("sample_indices")
        == "i=0..4095 inclusive; for each i, j=0 then j=1",
        "sample index order mismatch",
    )
    expected_derive = "SHA256(domain_utf8 || 00 || u32_be(i) || u8(j) || u32_be(k)); interpret digest big-endian and accept iff digest < p; retry k from 0 through 2^32-1"
    need(samples.get("derivation") == expected_derive, "sample derivation mismatch")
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
    e_values, l_values = expected_families(arithmetic)
    need(all(0 <= x < P for x in e_values + l_values), "boundary value outside field")
    pairs, membership_count = boundary_pairs(arithmetic)
    overlap = arithmetic.get("overlap")
    need(
        overlap
        == {
            "shared_values": ["0", "1", "p-2", "p-1"],
            "ordered_pairs_per_operation": 16,
            "family_memberships_per_operation": 169,
            "distinct_pairs_per_operation": 153,
        },
        "boundary accounting mismatch",
    )
    need(
        membership_count == 169 and len(pairs) == 153, "derived boundary count mismatch"
    )
    need(
        arithmetic.get("coverage_tags") == COVERAGE_TAGS, "named coverage tags mismatch"
    )
    anchors = validate_mutation_manifest(fixture.get("mutation_controls"))
    codec_inputs, codec_outputs = validate_codec_cases(fixture.get("codec_cases"))

    arithmetic_receipts: dict[str, Any] = {}
    for operation in ("add", "sub"):
        oracle = add_oracle if operation == "add" else sub_oracle
        raw_checker = add_raw_check if operation == "add" else sub_raw_check
        boundary_inputs: list[str] = []
        boundary_outputs: list[str] = []
        coverage_counts = {
            tag: 0 for tag in COVERAGE_TAGS if tag.startswith(operation + "-")
        }
        tagged_count = 0
        for a, b, labels in pairs:
            want = oracle(a, b)
            got, low, carry_or_borrow = raw_checker(a, b)
            compare_pinned(want, got, f"{operation} {hex32(a)} {hex32(b)}")
            need(0 <= want < P, "oracle output outside field")
            need(
                a + b == low + carry_or_borrow * R
                if operation == "add"
                else a - b == low - carry_or_borrow * R,
                f"{operation}: raw reconstruction failed",
            )
            boundary_inputs.append(f"{hex32(a)},{hex32(b)}")
            tags = [
                name
                for name, pair in COVERAGE_TAGS.items()
                if name.startswith(operation + "-")
                and (a, b) == tuple(parse_spec_value(x) for x in pair)
            ]
            for tag in tags:
                coverage_counts[tag] += 1
            boundary_outputs.append(
                f"{hex32(a)},{hex32(b)},{hex32(want)},{'|'.join(labels)},{'|'.join(tags)}"
            )
            tagged_count += len(labels)
        sample_inputs: list[str] = []
        sample_outputs: list[str] = []
        for i in range(4096):
            a, b = sample_value(i, 0), sample_value(i, 1)
            want = oracle(a, b)
            got, _, _ = raw_checker(a, b)
            compare_pinned(want, got, f"{operation} sample {i}")
            sample_inputs.append(f"{i},{hex32(a)},{hex32(b)}")
            sample_outputs.append(f"{i},{hex32(a)},{hex32(b)},{hex32(want)}")
        arithmetic_receipts[operation] = {
            "family_memberships": tagged_count,
            "coverage_tags": coverage_counts,
            "distinct_boundary_pairs": sha_rows(boundary_inputs),
            "boundary_outputs": sha_rows(boundary_outputs),
            "sample_pairs": sha_rows(sample_inputs),
            "sample_outputs": sha_rows(sample_outputs),
        }

    run_mutation_controls(fixture["codec_cases"], anchors)
    return {
        "arithmetic": arithmetic_receipts,
        "codec": {"inputs": sha_rows(codec_inputs), "outputs": sha_rows(codec_outputs)},
        "mutation_controls": {"oracle": len(ORACLE_MUTATIONS), "candidate_output": 0},
    }


def mutant_add_drop_carry(a: int, b: int) -> int:
    low = (a + b) & MASK
    return low - P if low >= P else low


def mutant_add_strict_correction(a: int, b: int) -> int:
    total = a + b
    return total - P if total > P else total


def mutant_sub_omit_correction(a: int, b: int) -> int:
    return (a - b) & MASK


def mutant_sub_invert_borrow(a: int, b: int) -> int:
    low = (a - b) & MASK
    wrong_borrow = int(a >= b)
    return (low + P) & MASK if wrong_borrow else low


def mutant_encode_little_endian(value: int) -> str:
    return value.to_bytes(32, "little").hex()


def mutant_encode_drop_first_octet(value: int) -> str:
    return value.to_bytes(32, "big")[1:].hex()


def mutant_decode_skip_range_check(raw: bytes) -> int | str:
    if len(raw) != 32:
        return "wrong_length"
    value = int.from_bytes(raw, "big")
    return "accepted" if value >= P else value


def mutant_decode_reject_p_minus_one(raw: bytes) -> int | str:
    if len(raw) != 32:
        return "wrong_length"
    value = int.from_bytes(raw, "big")
    return "noncanonical_field_integer" if value >= P - 1 else value


def run_mutation_controls(
    codecs: list[dict[str, Any]], anchors: list[dict[str, str]]
) -> None:
    by_id = {case["id"]: case for case in codecs}
    encode_one = by_id["encode-one"]
    one = parse_spec_value(encode_one["value"])
    detect_mutation(
        "wrong-endian-conversion",
        encode_one["expected_hex"],
        mutant_encode_little_endian(one),
    )
    detect_mutation(
        "dropped-leading-zero-octet",
        encode_one["expected_hex"],
        mutant_encode_drop_first_octet(one),
    )

    decode_p = by_id["decode-p"]
    detect_mutation(
        "decode-accepts-p-or-larger",
        decode_p["error"],
        mutant_decode_skip_range_check(bytes.fromhex(decode_p["input_hex"])),
    )
    decode_p_minus_one = by_id["decode-p-minus-one"]
    detect_mutation(
        "decode-rejects-p-minus-one",
        parse_spec_value(decode_p_minus_one["expected"]),
        mutant_decode_reject_p_minus_one(
            bytes.fromhex(decode_p_minus_one["input_hex"])
        ),
    )

    mutant_functions = {
        "discarded-top-carry": mutant_add_drop_carry,
        "greater-than-instead-of-greater-or-equal": mutant_add_strict_correction,
        "missing-subtraction-correction": mutant_sub_omit_correction,
        "reversed-borrow-no-borrow": mutant_sub_invert_borrow,
    }
    for anchor in anchors:
        name = anchor["id"]
        a, b = parse_spec_value(anchor["a"]), parse_spec_value(anchor["b"])
        pinned = parse_spec_value(anchor["expected"])
        oracle = add_oracle if anchor["operation"] == "add" else sub_oracle
        compare_pinned(pinned, oracle(a, b), name)
        mutant = mutant_functions[name](a, b)
        detect_mutation(name, pinned, mutant)


def run_fixture_tamper_controls(fixture: dict[str, Any]) -> int:
    """Make sure named input witnesses and JSON boolean flags stay pinned."""
    tampered: list[tuple[str, dict[str, Any]]] = []
    relabeled = copy.deepcopy(fixture)
    relabeled["codec_cases"][4]["input_hex"] = relabeled["codec_cases"][3]["input_hex"]
    tampered.append(("codec witness relabel", relabeled))
    for flag in (
        "published_add_sub_known_answer_vectors",
        "generated_values_are_standardized_vectors",
    ):
        ambiguous = copy.deepcopy(fixture)
        ambiguous["provenance"][flag] = 0
        tampered.append((f"ambiguous {flag} flag", ambiguous))
    accepted = copy.deepcopy(fixture)
    accepted["codec_cases"][3]["error"] = "accepted"
    tampered.append(("reject case marked accepted", accepted))

    for label, candidate in tampered:
        try:
            check_fixture(candidate)
        except (AssertionError, KeyError, ValueError):
            continue
        raise AssertionError(f"fixture tamper control passed unexpectedly: {label}")
    return len(tampered)


def run_fixture_input_guard_controls(fixture: dict[str, Any]) -> int:
    """Reject oversized bytes and family expressions before parsing them."""
    with tempfile.TemporaryDirectory(prefix="tls-f04b-fixture-guard-") as folder:
        oversized_path = Path(folder) / "oversized.json"
        oversized_path.write_bytes(b" " * (MAX_FIXTURE_BYTES + 1))
        try:
            load_fixture(oversized_path)
        except ValueError as error:
            need(
                str(error) == f"fixture exceeds {MAX_FIXTURE_BYTES}-byte limit",
                "oversized fixture failed for the expected byte limit",
            )
        else:
            raise AssertionError("oversized fixture was accepted")

    malformed = "2^999999999999"
    candidate = copy.deepcopy(fixture)
    candidate["arithmetic"]["families"]["E"][0] = malformed
    original_parser = parse_spec_value
    parsed_malformed_family = False

    def observed_parser(text: str) -> int:
        nonlocal parsed_malformed_family
        if text == malformed:
            parsed_malformed_family = True
            raise RuntimeError("untrusted family expression reached arithmetic parser")
        return original_parser(text)

    globals()["parse_spec_value"] = observed_parser
    try:
        try:
            check_fixture(candidate)
        except ValueError as error:
            need(
                str(error) == "boundary family definition mismatch",
                "malformed family failed for the exact manifest check",
            )
        else:
            raise AssertionError("malformed family manifest was accepted")
    finally:
        globals()["parse_spec_value"] = original_parser
    need(
        not parsed_malformed_family,
        "malformed family was parsed before exact manifest validation",
    )
    return 2


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", type=Path, default=CORPUS)
    parser.add_argument(
        "--check", action="store_true", help="check pinned receipts (the default mode)"
    )
    parser.add_argument("--print-receipts", action="store_true")
    args = parser.parse_args()
    fixture = load_fixture(args.fixture)
    receipts = check_fixture(fixture)
    tamper_count = run_fixture_tamper_controls(fixture)
    input_guard_count = run_fixture_input_guard_controls(fixture)
    if args.print_receipts:
        print(f"Fixture tamper controls: {tamper_count} rejected")
        print(f"Fixture input guard controls: {input_guard_count} rejected")
        print(json.dumps(receipts, sort_keys=True, indent=2))
        return
    need(
        fixture.get("receipts")
        == {
            "receipt_format": "SHA-256 over ordered ASCII rows, each terminated by LF; rows and field order are documented by oracle.py",
            **receipts,
        },
        "pinned receipts do not match generated corpus",
    )
    print(
        "TLS-F04b oracle: boundary, sampled, codec, and oracle mutation checks passed"
    )
    print(f"Fixture tamper controls: {tamper_count} rejected")
    print(f"Fixture input guard controls: {input_guard_count} rejected")
    print(json.dumps(receipts, sort_keys=True, separators=(",", ":")))


if __name__ == "__main__":
    main()
