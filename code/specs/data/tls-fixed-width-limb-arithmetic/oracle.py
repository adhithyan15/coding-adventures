"""Independent oracle validation for TLS-F03 fixed-width limb math.

This tool validates an integer equation model, fixed edge vectors, a separate
bit-at-a-time checker, exhaustive small-width domains, and seeded wider samples.
It never imports or invokes an implementation candidate. It uses Python's
standard library only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from collections.abc import Iterable
from pathlib import Path

CORPUS = Path(__file__).with_name("cases.json")
U64_MASK = (1 << 64) - 1
EXHAUSTIVE_WIDTHS = (4, 8)
WIDER_WIDTHS = (32, 64)
FIXTURE_WIDTHS = frozenset((*EXHAUSTIVE_WIDTHS, *WIDER_WIDTHS))
RANDOM_PAIRS_PER_OPERATION = 256
EXPECTED_BOUNDARY_VALUES = {
    32: [0, 1, 2, 2147483647, 2147483648, 2147483649, 4294967294, 4294967295],
    64: [
        0,
        1,
        2,
        9223372036854775807,
        9223372036854775808,
        9223372036854775809,
        18446744073709551614,
        18446744073709551615,
    ],
}
EXPECTED_SEEDS = {32: "0xF03B000000000020", 64: "0xF03B000000000040"}


def require_domain(width: int, a: int, b: int, input_bit: int) -> None:
    if type(width) is not int or width < 1:
        raise ValueError("width must be a positive integer")
    if type(a) is not int or type(b) is not int:
        raise ValueError("limbs must be integers")
    base = 1 << width
    if not 0 <= a < base or not 0 <= b < base:
        raise ValueError("limbs must be in [0, 2^width)")
    if type(input_bit) is not int or input_bit not in (0, 1):
        raise ValueError("carry-in/borrow-in must be the integer bit 0 or 1")


def add_oracle(width: int, a: int, b: int, carry_in: int) -> tuple[int, int]:
    """Return low limb and carry from the unbounded-integer equation."""
    require_domain(width, a, b, carry_in)
    base = 1 << width
    total = a + b + carry_in
    result, carry_out = total % base, total // base
    assert 0 <= total <= 2 * base - 1
    assert 0 <= result < base and carry_out in (0, 1)
    assert total == result + carry_out * base
    return result, carry_out


def sub_oracle(width: int, a: int, b: int, borrow_in: int) -> tuple[int, int]:
    """Return least-nonnegative residue and actual borrow from integer math."""
    require_domain(width, a, b, borrow_in)
    base = 1 << width
    difference = a - b - borrow_in
    result, borrow_out = difference % base, int(difference < 0)
    assert -base <= difference <= base - 1
    assert 0 <= result < base and borrow_out in (0, 1)
    assert difference == result - borrow_out * base
    return result, borrow_out


def add_bits(width: int, a: int, b: int, carry_in: int) -> tuple[int, int]:
    """A distinct bit-serial checker; it does not use whole-number addition."""
    carry = carry_in
    result = 0
    for bit_index in range(width):
        column = ((a >> bit_index) & 1) + ((b >> bit_index) & 1) + carry
        result |= (column & 1) << bit_index
        carry = column >> 1
    return result, carry


def sub_bits(width: int, a: int, b: int, borrow_in: int) -> tuple[int, int]:
    """A distinct bit-serial checker; it does not use whole-number subtraction."""
    borrow = borrow_in
    result = 0
    for bit_index in range(width):
        column = ((a >> bit_index) & 1) - ((b >> bit_index) & 1) - borrow
        if column < 0:
            column += 2
            borrow = 1
        else:
            borrow = 0
        result |= column << bit_index
    return result, borrow


def check_pair(
    width: int, operation: str, a: int, b: int, input_bit: int
) -> tuple[int, int]:
    if operation == "add":
        expected = add_oracle(width, a, b, input_bit)
        independent = add_bits(width, a, b, input_bit)
        modulus = 1 << width
        assert a + b + input_bit == expected[0] + expected[1] * modulus
    elif operation == "sub":
        expected = sub_oracle(width, a, b, input_bit)
        independent = sub_bits(width, a, b, input_bit)
        modulus = 1 << width
        assert a - b - input_bit == expected[0] - expected[1] * modulus
    else:
        raise ValueError(f"unknown operation {operation!r}")
    if expected != independent:
        raise AssertionError(
            f"{operation} bit-check disagreement width={width} a={a} b={b} bit={input_bit}: "
            f"integer={expected} bitwise={independent}"
        )
    return expected


def row_bytes(a: int, b: int, input_bit: int, result: int, output_bit: int) -> bytes:
    return f"{a},{b},{input_bit},{result},{output_bit}\n".encode("ascii")


def count_and_digest_rows(
    rows: Iterable[tuple[int, int, int, int, int]],
) -> tuple[int, str]:
    digest = hashlib.sha256()
    count = 0
    for row in rows:
        digest.update(row_bytes(*row))
        count += 1
    return count, digest.hexdigest()


def exhaustive_rows(
    width: int, operation: str
) -> Iterable[tuple[int, int, int, int, int]]:
    base = 1 << width
    for a in range(base):
        for b in range(base):
            for input_bit in (0, 1):
                result, output_bit = check_pair(width, operation, a, b, input_bit)
                yield (a, b, input_bit, result, output_bit)


def splitmix64_next(state: int) -> tuple[int, int]:
    """One SplitMix64 output; arithmetic is explicitly reduced modulo 2^64."""
    state = (state + 0x9E3779B97F4A7C15) & U64_MASK
    value = state
    value = ((value ^ (value >> 30)) * 0xBF58476D1CE4E5B9) & U64_MASK
    value = ((value ^ (value >> 27)) * 0x94D049BB133111EB) & U64_MASK
    value ^= value >> 31
    return state, value


def boundary_rows(
    width: int, operation: str, values: list[int]
) -> Iterable[tuple[int, int, int, int, int]]:
    for a in values:
        for b in values:
            for input_bit in (0, 1):
                result, output_bit = check_pair(width, operation, a, b, input_bit)
                yield (a, b, input_bit, result, output_bit)


def random_rows(
    width: int, operation: str, seed: int, count: int
) -> Iterable[tuple[int, int, int, int, int]]:
    state = seed & U64_MASK
    mask = (1 << width) - 1
    for _ in range(count):
        state, a = splitmix64_next(state)
        state, b = splitmix64_next(state)
        state, bit_word = splitmix64_next(state)
        input_bit = bit_word & 1
        result, output_bit = check_pair(width, operation, a & mask, b & mask, input_bit)
        yield (a & mask, b & mask, input_bit, result, output_bit)


def value(limbs: list[int], width: int) -> int:
    return sum(limb * (1 << (width * index)) for index, limb in enumerate(limbs))


def check_chain(case: dict[str, object]) -> None:
    width = case["width"]
    operation = case["operation"]
    a, b = case["a"], case["b"]
    input_bit = case["input_bit"]
    result, output_bit = case["result"], case["output_bit"]
    assert type(width) is int and type(operation) is str
    assert type(a) is list and type(b) is list and type(result) is list
    assert len(a) == len(b) == len(result) and len(a) == 2
    assert type(input_bit) is int and type(output_bit) is int
    assert all(type(x) is int for x in [*a, *b, *result])
    assert all(0 <= x < (1 << width) for x in [*a, *b, *result])
    assert input_bit in (0, 1) and output_bit in (0, 1)
    carry_or_borrow = input_bit
    expected_limbs = []
    for left, right in zip(a, b):
        out, carry_or_borrow = check_pair(
            width, operation, left, right, carry_or_borrow
        )
        expected_limbs.append(out)
    mismatch = compare_observed((result, output_bit), (expected_limbs, carry_or_borrow))
    if mismatch is not None:
        raise AssertionError(
            f"{case['id']}: pinned chain mismatch at {mismatch}: "
            f"expected={(result, output_bit)}, observed={(expected_limbs, carry_or_borrow)}"
        )
    base_n = 1 << (width * len(a))
    left_value, right_value, result_value = (
        value(a, width),
        value(b, width),
        value(result, width),
    )
    if operation == "add":
        assert (
            left_value + right_value + input_bit == result_value + output_bit * base_n
        )
    else:
        assert (
            left_value - right_value - input_bit == result_value - output_bit * base_n
        )


def compare_observed(
    expected: tuple[int | list[int], int], observed: tuple[int | list[int], int]
) -> str | None:
    expected_result, expected_bit = expected
    observed_result, observed_bit = observed
    if isinstance(expected_result, list):
        if not isinstance(observed_result, list):
            return "result"
        if len(expected_result) != len(observed_result):
            return "result.length"
        for index, (want, got) in enumerate(zip(expected_result, observed_result)):
            if want != got:
                return f"result.limb[{index}]"
    elif expected_result != observed_result:
        return "result"
    if expected_bit != observed_bit:
        return "output_bit"
    return None


def check_mutation_control(
    name: str,
    expected: tuple[int | list[int], int],
    observed: tuple[int | list[int], int],
    expected_field: str,
) -> None:
    if observed == expected:
        raise AssertionError(f"{name}: mutation did not change the observed output")
    actual_field = compare_observed(expected, observed)
    if actual_field != expected_field:
        raise AssertionError(
            f"{name}: expected mismatch at {expected_field}, got {actual_field}"
        )


def check_negative_controls(cases: dict[str, object]) -> None:
    edge = {case["id"]: case for case in cases["edge_cases"]}
    chains = {case["id"]: case for case in cases["chains"]}
    add = edge["add-max-plus-one"]
    expected_add = (add["result"], add["output_bit"])
    check_mutation_control(
        "add carry mutation",
        expected_add,
        (expected_add[0], expected_add[1] ^ 1),
        "output_bit",
    )
    check_mutation_control(
        "add result mutation",
        expected_add,
        ((expected_add[0] + 1) % 16, expected_add[1]),
        "result",
    )
    sub = edge["sub-minimum-negative-d"]
    expected_sub = (sub["result"], sub["output_bit"])
    check_mutation_control(
        "sub borrow mutation",
        expected_sub,
        (expected_sub[0], expected_sub[1] ^ 1),
        "output_bit",
    )
    order_case = chains["add-two-limb-order-control"]
    expected_chain = (order_case["result"], order_case["output_bit"])
    check_mutation_control(
        "limb-order mutation",
        expected_chain,
        (list(reversed(expected_chain[0])), expected_chain[1]),
        "result.limb[0]",
    )

    invalid_inputs = [
        (4, 16, 0, 0),
        (4, -1, 0, 0),
        (4, 0, 16, 0),
        (4, 0, -1, 0),
        (4, 0, 0, -1),
        (4, 0, 0, 2),
    ]
    for width, a, b, bit in invalid_inputs:
        for oracle in (add_oracle, sub_oracle):
            try:
                oracle(width, a, b, bit)
            except ValueError:
                continue
            raise AssertionError(
                f"negative input control accepted: {(width, a, b, bit)}"
            )


def require_exact_widths(
    rows: object, expected_widths: tuple[int, ...], label: str
) -> list[dict[str, object]]:
    if type(rows) is not list:
        raise AssertionError(f"{label} must be an array")
    if any(type(row) is not dict for row in rows):
        raise AssertionError(f"{label} entries must be objects")
    widths = [row.get("width") for row in rows]
    if any(type(width) is not int for width in widths):
        raise AssertionError(f"{label} widths must be integers")
    if widths != list(expected_widths):
        raise AssertionError(
            f"{label} widths must be exactly ordered {list(expected_widths)}, found {widths}"
        )
    return rows


def validate_fixture_widths(cases: dict[str, object]) -> None:
    # This runs before fixture values reach any shift, domain loop, or allocation.
    require_exact_widths(
        cases.get("exhaustive_domains"), EXHAUSTIVE_WIDTHS, "exhaustive_domains"
    )
    require_exact_widths(cases.get("wider_samples"), WIDER_WIDTHS, "wider_samples")
    for collection in ("edge_cases", "chains"):
        rows = cases.get(collection)
        if type(rows) is not list:
            raise AssertionError(f"{collection} must be an array")
        for case in rows:
            if type(case) is not dict:
                raise AssertionError(f"{collection} entries must be objects")
            width = case.get("width")
            if type(width) is not int or width not in FIXTURE_WIDTHS:
                raise AssertionError(
                    f"{collection} width must be one of {sorted(FIXTURE_WIDTHS)}; found {width!r}"
                )


def check_receipts(cases: dict[str, object], print_receipts: bool) -> dict[str, object]:
    domains = require_exact_widths(
        cases.get("exhaustive_domains"), EXHAUSTIVE_WIDTHS, "exhaustive_domains"
    )
    samples = require_exact_widths(
        cases.get("wider_samples"), WIDER_WIDTHS, "wider_samples"
    )
    receipt: dict[str, object] = {"exhaustive": {}, "wider_samples": {}}
    for domain in domains:
        width = domain["width"]
        expected_count = (1 << width) * (1 << width) * 2
        for operation in ("add", "sub"):
            count, actual_sha = count_and_digest_rows(exhaustive_rows(width, operation))
            if (
                count != expected_count
                or domain[f"{operation}_cases"] != expected_count
            ):
                raise AssertionError(f"width={width} {operation} domain count mismatch")
            pinned_sha = domain["expected_sha256"][operation]
            if not print_receipts and actual_sha != pinned_sha:
                raise AssertionError(
                    f"width={width} {operation} receipt mismatch: {actual_sha} != {pinned_sha}"
                )
            receipt["exhaustive"][f"{width}_{operation}"] = {
                "cases": count,
                "sha256": actual_sha,
            }

    for sample in samples:
        width = sample["width"]
        values = sample["boundary_values"]
        if values != EXPECTED_BOUNDARY_VALUES[width]:
            raise AssertionError(
                f"width={width} boundary values differ from the pinned set"
            )
        if sample["random_seed"] != EXPECTED_SEEDS[width]:
            raise AssertionError(
                f"width={width} random seed differs from the pinned seed"
            )
        if sample["random_pairs_per_operation"] != RANDOM_PAIRS_PER_OPERATION:
            raise AssertionError(
                f"width={width} random_pairs_per_operation must be {RANDOM_PAIRS_PER_OPERATION}"
            )
        seed_base = int(sample["random_seed"], 16)
        boundary_count = len(values) * len(values) * 2
        if sample["boundary_cases_per_operation"] != boundary_count:
            raise AssertionError(f"width={width} boundary case count mismatch")
        width_receipt = {}
        for operation in ("add", "sub"):
            random_seed = seed_base ^ (0xAADD if operation == "add" else 0x5B00)
            sources = (
                ("boundary", boundary_rows(width, operation, values)),
                (
                    "random",
                    random_rows(
                        width,
                        operation,
                        random_seed,
                        sample["random_pairs_per_operation"],
                    ),
                ),
            )
            for suffix, rows in sources:
                count, actual_sha = count_and_digest_rows(rows)
                key = f"{operation}_{suffix}"
                pinned_sha = sample["expected_sha256"][key]
                expected_count = (
                    boundary_count
                    if suffix == "boundary"
                    else RANDOM_PAIRS_PER_OPERATION
                )
                if count != expected_count:
                    raise AssertionError(
                        f"width={width} {key} count {count} != {expected_count}"
                    )
                if not print_receipts and actual_sha != pinned_sha:
                    raise AssertionError(
                        f"width={width} {key} receipt mismatch: {actual_sha} != {pinned_sha}"
                    )
                width_receipt[key] = {"cases": count, "sha256": actual_sha}
        receipt["wider_samples"][str(width)] = width_receipt
    if print_receipts:
        print(json.dumps(receipt, indent=2, sort_keys=True))
    else:
        for width, operation_rows in receipt["exhaustive"].items():
            print(
                f"exhaustive {width}: {operation_rows['cases']} cases sha256={operation_rows['sha256']}"
            )
        for width, rows in receipt["wider_samples"].items():
            for kind, item in rows.items():
                print(
                    f"sample {width} {kind}: {item['cases']} cases sha256={item['sha256']}"
                )
    return receipt


def check_fixture(cases: dict[str, object]) -> None:
    if cases.get("schema") != "tls-fixed-width-limb-arithmetic-v1":
        raise AssertionError("unsupported fixture schema")
    if cases.get("contract") != "code/specs/tls-fixed-width-limb-arithmetic.md":
        raise AssertionError("fixture contract path drift")
    provenance = cases.get("provenance")
    if (
        not isinstance(provenance, dict)
        or provenance.get("normative_external_vector_set") is not False
    ):
        raise AssertionError(
            "fixture provenance must state its mathematical source and limits"
        )
    if (
        cases.get("receipt_encoding")
        != "UTF-8 decimal rows a,b,input_bit,result,output_bit followed by LF; lower-case SHA-256."
    ):
        raise AssertionError("receipt encoding drift")
    validate_fixture_widths(cases)
    for case in cases["edge_cases"]:
        if not isinstance(case.get("provenance"), str) or not case["provenance"]:
            raise AssertionError(f"{case.get('id', '?')}: missing provenance")
        width = case["width"]
        operation = case["operation"]
        expected = (case["result"], case["output_bit"])
        observed = check_pair(width, operation, case["a"], case["b"], case["input_bit"])
        mismatch = compare_observed(expected, observed)
        if mismatch is not None:
            raise AssertionError(
                f"{case['id']}: pinned edge mismatch at {mismatch}: "
                f"expected={expected}, observed={observed}"
            )
    for case in cases["chains"]:
        if not isinstance(case.get("provenance"), str) or not case["provenance"]:
            raise AssertionError(f"{case.get('id', '?')}: missing provenance")
        check_chain(case)
    check_negative_controls(cases)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument(
        "--check", action="store_true", help="validate pinned corpus and all domains"
    )
    group.add_argument(
        "--print-receipts",
        action="store_true",
        help="print computed receipts for review",
    )
    args = parser.parse_args()
    if sys.flags.optimize:
        print(
            "limb-oracle-invalid: run without Python optimization so checks remain active",
            file=sys.stderr,
        )
        return 2
    try:
        raw = CORPUS.read_bytes()
        cases = json.loads(raw.decode("utf-8"))
        check_fixture(cases)
        check_receipts(cases, args.print_receipts)
        if args.check:
            print(
                f"oracle validation only: {len(cases['edge_cases'])} pinned edges, "
                f"{len(cases['chains'])} chains; fixture sha256={hashlib.sha256(raw).hexdigest()}"
            )
        return 0
    except (
        AssertionError,
        KeyError,
        TypeError,
        ValueError,
        OSError,
        UnicodeDecodeError,
        json.JSONDecodeError,
    ) as error:
        print(f"limb-oracle-invalid: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
