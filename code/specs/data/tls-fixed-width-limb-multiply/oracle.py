"""Independent finite oracle validation for TLS-F03e limb multiplication.

The direct oracle uses arbitrary-precision integer multiplication. Every
generated result is compared with a separate shift-and-add multiplication
checker that does not use the multiplication operator. This script validates
the mathematical fixture only; it never calls a language candidate.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from collections.abc import Iterable, Iterator
from pathlib import Path
from typing import TypeAlias

CORPUS = Path(__file__).with_name("cases.json")
WIDTHS = (4, 8, 32, 64)
U64_MASK = (1 << 64) - 1
WIDE_RANDOM_COUNT = 4096
MAC_RANDOM_COUNT = 4096
BOUNDARY_COUNT = 256
MUTATION_IDS = ("swapped-wide-limbs", "omitted-addend", "truncated-full-carry")
EXPECTED_EDGE_VECTORS = [
    {
        "id": "wide-zero",
        "operation": "wide_product",
        "width": "4",
        "a": "0",
        "b": "0",
        "lo": "0",
        "hi_or_carry_out": "0",
    },
    {
        "id": "wide-all-max",
        "operation": "wide_product",
        "width": "4",
        "a": "15",
        "b": "15",
        "lo": "1",
        "hi_or_carry_out": "14",
    },
    {
        "id": "wide-64-all-max",
        "operation": "wide_product",
        "width": "64",
        "a": "18446744073709551615",
        "b": "18446744073709551615",
        "lo": "1",
        "hi_or_carry_out": "18446744073709551614",
    },
    {
        "id": "mac-zero",
        "operation": "multiply_accumulate",
        "width": "4",
        "a": "0",
        "b": "0",
        "addend": "0",
        "carry_in": "0",
        "lo": "0",
        "hi_or_carry_out": "0",
    },
    {
        "id": "mac-all-max",
        "operation": "multiply_accumulate",
        "width": "4",
        "a": "15",
        "b": "15",
        "addend": "15",
        "carry_in": "15",
        "lo": "15",
        "hi_or_carry_out": "15",
    },
    {
        "id": "mac-64-all-max",
        "operation": "multiply_accumulate",
        "width": "64",
        "a": "18446744073709551615",
        "b": "18446744073709551615",
        "addend": "18446744073709551615",
        "carry_in": "18446744073709551615",
        "lo": "18446744073709551615",
        "hi_or_carry_out": "18446744073709551615",
    },
    {
        "id": "mac-addend-only",
        "operation": "multiply_accumulate",
        "width": "4",
        "a": "0",
        "b": "0",
        "addend": "1",
        "carry_in": "0",
        "lo": "1",
        "hi_or_carry_out": "0",
    },
    {
        "id": "mac-full-carry-only",
        "operation": "multiply_accumulate",
        "width": "4",
        "a": "0",
        "b": "0",
        "addend": "0",
        "carry_in": "15",
        "lo": "15",
        "hi_or_carry_out": "0",
    },
]

Row: TypeAlias = tuple[int, int, int | None, int | None]


class InputDomainError(ValueError):
    """Named invalid argument in the abstract mathematical input domain."""

    def __init__(self, label: str, width: int):
        self.label = label
        super().__init__(f"{label} must be in [0, 2^{width})")


def parse_decimal(text: object, label: str) -> int:
    """Parse one canonical decimal integer from the portable fixture."""
    if type(text) is not str or not text:
        raise ValueError(f"{label} must be a decimal string")
    if text == "0":
        return 0
    if text.startswith("-"):
        digits = text[1:]
        if not digits or digits[0] == "0" or not digits.isdigit():
            raise ValueError(f"{label} is not canonical decimal")
    elif text[0] == "0" or not text.isdigit():
        raise ValueError(f"{label} is not canonical decimal")
    value = int(text, 10)
    if str(value) != text:
        raise ValueError(f"{label} is not canonical decimal")
    return value


def parse_width(text: object) -> int:
    width = parse_decimal(text, "width")
    if width not in WIDTHS:
        raise ValueError(f"unsupported width {width}")
    return width


def require_inputs(width: int, **inputs: int) -> None:
    """Validate each labeled operand separately without narrowing it."""
    if width not in WIDTHS:
        raise ValueError("width must be one of 4, 8, 32, 64")
    base = 1 << width
    for label, value in inputs.items():
        if type(value) is not int or not 0 <= value < base:
            raise InputDomainError(label, width)


def direct_oracle(width: int, a: int, b: int) -> tuple[int, int]:
    """Use arbitrary-precision multiplication and quotient/remainder."""
    require_inputs(width, a=a, b=b)
    base = 1 << width
    product = a * b
    lo, hi = product % base, product // base
    assert 0 <= product <= (base - 1) ** 2
    assert 0 <= lo < base and 0 <= hi <= base - 2
    assert product == lo + base * hi
    return lo, hi


def direct_mac_oracle(
    width: int, a: int, b: int, addend: int, carry_in: int
) -> tuple[int, int]:
    """Use the exact unbounded integer MAC equation."""
    require_inputs(width, a=a, b=b, addend=addend, carry_in=carry_in)
    base = 1 << width
    total = a * b + addend + carry_in
    lo, carry_out = total % base, total // base
    assert 0 <= total <= base * base - 1
    assert 0 <= lo < base and 0 <= carry_out < base
    assert total == lo + base * carry_out
    return lo, carry_out


def shift_add_product(a: int, b: int) -> int:
    """Compute a product by bit decomposition, without direct multiplication."""
    result = 0
    shifted = a
    multiplier = b
    while multiplier:
        if multiplier & 1:
            result += shifted
        shifted <<= 1
        multiplier >>= 1
    return result


def shift_add_checker(
    width: int,
    a: int,
    b: int,
    addend: int | None,
    carry_in: int | None,
) -> tuple[int, int]:
    """Reconstruct product by shift/add, then split into base-B limbs."""
    product = shift_add_product(a, b)
    base = 1 << width
    if addend is None:
        assert carry_in is None
        total = product
    else:
        assert carry_in is not None
        total = product + addend + carry_in
    return total % base, total // base


def check_one(operation: str, width: int, row: Row) -> tuple[int, int]:
    a, b, addend, carry_in = row
    if operation == "wide_product":
        expected = direct_oracle(width, a, b)
        checked = shift_add_checker(width, a, b, None, None)
        bound = ((1 << width) - 1) ** 2
    elif operation == "multiply_accumulate":
        assert addend is not None and carry_in is not None
        expected = direct_mac_oracle(width, a, b, addend, carry_in)
        checked = shift_add_checker(width, a, b, addend, carry_in)
        bound = (1 << (2 * width)) - 1
    else:
        raise ValueError(f"unknown operation {operation!r}")
    if expected != checked:
        raise AssertionError(
            f"{operation} checker disagreement width={width} inputs={row[:4]}: "
            f"direct={expected} shift_add={checked}"
        )
    assert 0 <= expected[0] < (1 << width)
    assert 0 <= expected[1] < (1 << width)
    assert expected[0] + expected[1] * (1 << width) <= bound
    return expected


def splitmix64_next(state: int) -> tuple[int, int]:
    """One output from SplitMix64 with explicit modulo-2^64 arithmetic."""
    state = (state + 0x9E3779B97F4A7C15) & U64_MASK
    value = state
    value = ((value ^ (value >> 30)) * 0xBF58476D1CE4E5B9) & U64_MASK
    value = ((value ^ (value >> 27)) * 0x94D049BB133111EB) & U64_MASK
    value ^= value >> 31
    return state, value


def random_words(
    seed: str, width: int, count: int, words_per_case: int
) -> Iterator[tuple[int, ...]]:
    state = int(seed, 16)
    mask = (1 << width) - 1
    for _ in range(count):
        words = []
        for _ in range(words_per_case):
            state, word = splitmix64_next(state)
            words.append(word & mask)
        yield tuple(words)


def wide_boundary_values(width: int) -> list[int]:
    base = 1 << width
    return [
        0,
        1,
        2,
        3,
        base // 4 - 1,
        base // 4,
        base // 4 + 1,
        base // 2 - 1,
        base // 2,
        base // 2 + 1,
        (3 * base) // 4 - 1,
        (3 * base) // 4,
        (3 * base) // 4 + 1,
        base - 3,
        base - 2,
        base - 1,
    ]


def make_row(a: int, b: int, addend: int | None, carry_in: int | None) -> Row:
    return (a, b, addend, carry_in)


def fixture_wide_boundary_values(fixture: dict[str, object], width: int) -> list[int]:
    raw = fixture["generators"]["wide_boundary_values"][str(width)]
    if type(raw) is not list:
        raise AssertionError(f"width={width} boundary values must be an array")
    return [parse_decimal(value, "wide boundary value") for value in raw]


def fixture_edge_values(fixture: dict[str, object], width: int) -> list[int]:
    raw = fixture["generators"]["multiply_accumulate"]["edge_values_by_width"][
        str(width)
    ]
    if type(raw) is not list:
        raise AssertionError(f"width={width} MAC edge values must be an array")
    return [parse_decimal(value, "MAC edge value") for value in raw]


def validate_generators(fixture: dict[str, object]) -> None:
    generators = fixture.get("generators")
    if type(generators) is not dict:
        raise AssertionError("generators must be an object")
    splitmix_description = (
        "state += 0x9e3779b97f4a7c15 modulo 2^64; z=state; "
        "z=(z xor (z>>30))*0xbf58476d1ce4e5b9 modulo 2^64; "
        "z=(z xor (z>>27))*0x94d049bb133111eb modulo 2^64; output=z xor (z>>31)"
    )
    if generators.get("splitmix64") != splitmix_description:
        raise AssertionError("SplitMix64 generator definition drifted")
    expected_wide = {
        "exhaustive_widths": ["4", "8"],
        "sampled_widths": ["32", "64"],
        "boundary_count": BOUNDARY_COUNT,
        "random_count": WIDE_RANDOM_COUNT,
        "seeds": {"32": "0x3200000000000001", "64": "0x6400000000000001"},
    }
    if generators.get("wide_product") != expected_wide:
        raise AssertionError("wide product domain or seeds drifted")
    expected_mac = {
        "exhaustive_widths": ["4"],
        "edge_cartesian_widths": ["8"],
        "sampled_widths": ["8", "32", "64"],
        "boundary_count": BOUNDARY_COUNT,
        "random_count": MAC_RANDOM_COUNT,
        "edge_values_by_width": {"8": ["0", "1", "254", "255"]},
        "seeds": {
            "8": "0x0800000000000001",
            "32": "0x3200000000000002",
            "64": "0x6400000000000002",
        },
    }
    if generators.get("multiply_accumulate") != expected_mac:
        raise AssertionError("multiply-accumulate domain or seeds drifted")
    expected_boundaries = {
        str(width): [str(value) for value in wide_boundary_values(width)]
        for width in (32, 64)
    }
    if generators.get("wide_boundary_values") != expected_boundaries:
        raise AssertionError("wide boundary values drifted")
    expected_indexing = {
        "product": "for i in 0..255: a=values[i mod 16], b=values[floor(i/16)]",
        "multiply_accumulate": (
            "for i in 0..255: a=values[i mod 16], b=values[floor(i/16)], "
            "addend=values[(5*i+floor(i/16)) mod 16], "
            "carry_in=values[(7*i+3*floor(i/16)) mod 16]"
        ),
    }
    if generators.get("boundary_indexing") != expected_indexing:
        raise AssertionError("boundary row indexing drifted")


def product_rows(width: int, fixture: dict[str, object]) -> Iterator[Row]:
    if width in (4, 8):
        base = 1 << width
        for a in range(base):
            for b in range(base):
                yield make_row(a, b, None, None)
        return

    values = fixture_wide_boundary_values(fixture, width)
    for i in range(BOUNDARY_COUNT):
        yield make_row(values[i % 16], values[i // 16], None, None)
    spec = fixture["generators"]["wide_product"]
    seed = spec["seeds"][str(width)]
    for a, b in random_words(seed, width, WIDE_RANDOM_COUNT, 2):
        yield make_row(a, b, None, None)


def mac_rows(width: int, fixture: dict[str, object]) -> Iterator[Row]:
    if width == 4:
        base = 1 << width
        for a in range(base):
            for b in range(base):
                for addend in range(base):
                    for carry_in in range(base):
                        yield make_row(a, b, addend, carry_in)
        return

    if width == 8:
        values = fixture_edge_values(fixture, 8)
        for a in values:
            for b in values:
                for addend in values:
                    for carry_in in values:
                        yield make_row(a, b, addend, carry_in)

    values = fixture_wide_boundary_values(fixture, width) if width > 8 else None
    if values is not None:
        for i in range(BOUNDARY_COUNT):
            a_index = i % 16
            b_index = i // 16
            addend_index = (5 * i + b_index) % 16
            carry_index = (7 * i + 3 * b_index) % 16
            yield make_row(
                values[a_index],
                values[b_index],
                values[addend_index],
                values[carry_index],
            )

    spec = fixture["generators"]["multiply_accumulate"]
    seed = spec["seeds"][str(width)]
    for a, b, addend, carry_in in random_words(seed, width, MAC_RANDOM_COUNT, 4):
        yield make_row(a, b, addend, carry_in)


def canonical_input(operation: str, width: int, row: Row) -> bytes:
    a, b, addend, carry_in = row
    addend_text = "-" if addend is None else str(addend)
    carry_text = "-" if carry_in is None else str(carry_in)
    return f"{operation}|{width}|{a}|{b}|{addend_text}|{carry_text}\n".encode("ascii")


def canonical_output(operation: str, width: int, result: tuple[int, int]) -> bytes:
    return f"{operation}|{width}|{result[0]}|{result[1]}\n".encode("ascii")


def receipt_for_domain(
    operation: str, width: int, rows: Iterable[Row]
) -> dict[str, object]:
    input_hash = hashlib.sha256()
    output_hash = hashlib.sha256()
    count = 0
    for row in rows:
        expected = check_one(operation, width, row)
        input_hash.update(canonical_input(operation, width, row))
        output_hash.update(canonical_output(operation, width, expected))
        count += 1
    return {
        "operation": operation,
        "width": str(width),
        "count": count,
        "input_sha256": input_hash.hexdigest(),
        "output_sha256": output_hash.hexdigest(),
    }


def expected_count(operation: str, width: int) -> int:
    if operation == "wide_product":
        return (
            (1 << (2 * width))
            if width in (4, 8)
            else BOUNDARY_COUNT + WIDE_RANDOM_COUNT
        )
    if operation == "multiply_accumulate":
        if width == 4:
            return 1 << (4 * width)
        return (256 if width == 8 else BOUNDARY_COUNT) + MAC_RANDOM_COUNT
    raise ValueError(f"unknown operation {operation!r}")


def validate_receipt_schema(
    fixture: dict[str, object], allow_empty: bool
) -> list[dict[str, object]]:
    expected_keys = [
        (op, str(width))
        for op in ("wide_product", "multiply_accumulate")
        for width in WIDTHS
    ]
    receipts = fixture.get("receipts")
    if type(receipts) is not list:
        raise AssertionError("receipts must be an ordered array")
    if allow_empty and receipts == []:
        return []
    actual_keys = [
        (row.get("operation"), row.get("width"))
        for row in receipts
        if type(row) is dict
    ]
    if actual_keys != expected_keys:
        raise AssertionError(
            f"receipt keys must be exactly {expected_keys}; found {actual_keys}"
        )
    for row in receipts:
        if type(row.get("count")) is not int or row["count"] != expected_count(
            row["operation"], int(row["width"])
        ):
            raise AssertionError(
                f"invalid pinned count for {row.get('operation')} width={row.get('width')}"
            )
        for field in ("input_sha256", "output_sha256"):
            digest = row.get(field)
            if (
                type(digest) is not str
                or len(digest) != 64
                or any(ch not in "0123456789abcdef" for ch in digest)
            ):
                raise AssertionError(
                    f"invalid {field} for {row.get('operation')} width={row.get('width')}"
                )
    return receipts


def check_edges(fixture: dict[str, object]) -> None:
    rows = fixture.get("edge_vectors")
    if rows != EXPECTED_EDGE_VECTORS:
        raise AssertionError("pinned edge-vector definitions drifted")
    assert isinstance(rows, list)
    for case in rows:
        if type(case) is not dict:
            raise AssertionError("edge vector rows must be objects")
        width = parse_width(case.get("width"))
        operation = case.get("operation")
        a, b = parse_decimal(case.get("a"), "a"), parse_decimal(case.get("b"), "b")
        if operation == "wide_product":
            observed = direct_oracle(width, a, b)
        elif operation == "multiply_accumulate":
            observed = direct_mac_oracle(
                width,
                a,
                b,
                parse_decimal(case.get("addend"), "addend"),
                parse_decimal(case.get("carry_in"), "carry_in"),
            )
        else:
            raise AssertionError(f"unknown edge operation {operation!r}")
        expected = (
            parse_decimal(case.get("lo"), "lo"),
            parse_decimal(case.get("hi_or_carry_out"), "hi_or_carry_out"),
        )
        if operation == "wide_product":
            checked = shift_add_checker(width, a, b, None, None)
        else:
            checked = shift_add_checker(
                width,
                a,
                b,
                parse_decimal(case["addend"], "addend"),
                parse_decimal(case["carry_in"], "carry_in"),
            )
        observed_mismatch = compare_observed(expected, observed)
        checked_mismatch = compare_observed(expected, checked)
        if observed_mismatch is not None or checked_mismatch is not None:
            raise AssertionError(
                f"{case.get('id')}: pinned edge mismatch expected={expected} observed={observed}"
            )


def check_invalid_inputs(fixture: dict[str, object]) -> int:
    invalid = fixture.get("invalid_arguments")
    if (
        type(invalid) is not dict
        or invalid.get("values") != ["-1", "B"]
        or invalid.get("wide_product_labels") != ["a", "b"]
        or invalid.get("multiply_accumulate_labels") != ["a", "b", "addend", "carry_in"]
        or invalid.get("widths") != [str(width) for width in WIDTHS]
    ):
        raise AssertionError("invalid argument controls drifted")
    checks = 0
    for width_text in fixture["widths"]:
        width = parse_width(width_text)
        base = 1 << width
        for operation, labels in (
            ("wide_product", invalid["wide_product_labels"]),
            ("multiply_accumulate", invalid["multiply_accumulate_labels"]),
        ):
            for label in labels:
                for bad_value in (-1, base):
                    inputs = {name: 0 for name in labels}
                    inputs[label] = bad_value
                    try:
                        require_inputs(width, **inputs)
                    except InputDomainError as error:
                        if error.label != label:
                            raise AssertionError(
                                f"{operation} invalid {label} was rejected at wrong field: {error}"
                            ) from error
                    else:
                        raise AssertionError(
                            f"{operation} accepted invalid {label}={bad_value} at width={width}"
                        )
                    checks += 1
    return checks


def compare_observed(
    expected: tuple[int, int], observed: tuple[int, int]
) -> str | None:
    if expected[0] != observed[0]:
        return "lo"
    if expected[1] != observed[1]:
        return "hi_or_carry_out"
    return None


def check_mutation_controls(fixture: dict[str, object]) -> int:
    vectors = {row["id"]: row for row in fixture["edge_vectors"]}
    controls = fixture.get("mutation_witnesses")
    if type(controls) is not list or [row.get("id") for row in controls] != list(
        MUTATION_IDS
    ):
        raise AssertionError(
            f"mutation IDs must be exactly ordered {list(MUTATION_IDS)}"
        )
    expected_control_rows = [
        {
            "id": MUTATION_IDS[0],
            "edge_vector": "wide-all-max",
            "mutation": "swap lo and hi_or_carry_out",
        },
        {
            "id": MUTATION_IDS[1],
            "edge_vector": "mac-addend-only",
            "mutation": "compute as if addend were zero",
        },
        {
            "id": MUTATION_IDS[2],
            "edge_vector": "mac-full-carry-only",
            "mutation": "replace carry_in with carry_in mod 2",
        },
    ]
    if controls != expected_control_rows:
        raise AssertionError("mutation witness definitions drifted")
    count = 0
    for control in controls:
        case = vectors[control["edge_vector"]]
        width = parse_width(case["width"])
        operation = case["operation"]
        a, b = parse_decimal(case["a"], "a"), parse_decimal(case["b"], "b")
        if operation == "wide_product":
            expected = direct_oracle(width, a, b)
        else:
            expected = direct_mac_oracle(
                width,
                a,
                b,
                parse_decimal(case["addend"], "addend"),
                parse_decimal(case["carry_in"], "carry_in"),
            )
        pinned = (
            parse_decimal(case["lo"], "lo"),
            parse_decimal(case["hi_or_carry_out"], "hi_or_carry_out"),
        )
        if compare_observed(pinned, expected) is not None:
            raise AssertionError(
                f"{case['id']}: mutation witness expected value is not pinned"
            )
        if control["id"] == "swapped-wide-limbs":
            observed = (expected[1], expected[0])
        elif control["id"] == "omitted-addend":
            observed = direct_mac_oracle(
                width, a, b, 0, parse_decimal(case["carry_in"], "carry_in")
            )
        elif control["id"] == "truncated-full-carry":
            carry = parse_decimal(case["carry_in"], "carry_in")
            observed = direct_mac_oracle(
                width, a, b, parse_decimal(case["addend"], "addend"), carry & 1
            )
        else:
            raise AssertionError(f"unknown mutation control {control.get('id')}")
        mismatch = compare_observed(pinned, observed)
        if mismatch is None or mismatch != "lo":
            raise AssertionError(
                f"{control['id']}: mutation did not alter the observed output"
            )
        count += 1
    return count


def validate_fixture(
    fixture: object, allow_empty_receipts: bool = False
) -> dict[str, object]:
    if type(fixture) is not dict:
        raise AssertionError("fixture must be a JSON object")
    if fixture.get("schema") != "tls-fixed-width-limb-multiply-v1":
        raise AssertionError("fixture schema mismatch")
    if fixture.get("contract") != "code/specs/tls-fixed-width-limb-multiply.md":
        raise AssertionError("contract path mismatch")
    if fixture.get("model") != (
        "unsigned one-limb wide product and one product plus one addend and one full-limb carry-in"
    ):
        raise AssertionError("mathematical model description drifted")
    if fixture.get("widths") != [str(width) for width in WIDTHS]:
        raise AssertionError("supported widths must be exactly ordered 4/8/32/64")
    if fixture.get("receipt_encoding") != {
        "input_row": "operation|width|a|b|addend|carry_in\\n",
        "output_row": "operation|width|lo|hi_or_carry_out\\n",
        "missing_mac_fields": "-",
        "encoding": (
            "UTF-8; canonical decimal strings for width and every operand/output; "
            "SHA-256 per operation and width, separately for inputs and outputs"
        ),
    }:
        raise AssertionError("receipt encoding description drifted")
    validate_generators(fixture)
    receipts = validate_receipt_schema(fixture, allow_empty_receipts)
    check_edges(fixture)
    invalid_count = check_invalid_inputs(fixture)
    mutation_count = check_mutation_controls(fixture)
    computed: list[dict[str, object]] = []
    for operation in ("wide_product", "multiply_accumulate"):
        for width in WIDTHS:
            if operation == "wide_product":
                rows = product_rows(width, fixture)
            else:
                rows = mac_rows(width, fixture)
            computed.append(receipt_for_domain(operation, width, rows))
    return {
        "receipts": computed,
        "pinned_receipts": receipts,
        "invalid_argument_checks": invalid_count,
        "mutation_controls": mutation_count,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    choice = parser.add_mutually_exclusive_group(required=True)
    choice.add_argument(
        "--check", action="store_true", help="check every domain and pinned digest"
    )
    choice.add_argument(
        "--print-receipts",
        action="store_true",
        help="print freshly computed counts and digests",
    )
    args = parser.parse_args()
    if sys.flags.optimize:
        print("tls-limb-multiply-oracle: refusing optimized Python", file=sys.stderr)
        return 2
    try:
        raw = CORPUS.read_bytes()
        fixture = json.loads(raw.decode("utf-8"))
        result = validate_fixture(fixture, allow_empty_receipts=args.print_receipts)
        mismatches = []
        if result["pinned_receipts"]:
            for actual, pinned in zip(
                result["receipts"], result["pinned_receipts"], strict=True
            ):
                for field in (
                    "operation",
                    "width",
                    "count",
                    "input_sha256",
                    "output_sha256",
                ):
                    if actual[field] != pinned[field]:
                        mismatches.append(
                            f"{actual['operation']} width={actual['width']} {field}"
                        )
        if args.check and mismatches:
            raise AssertionError("pinned receipt mismatch: " + ", ".join(mismatches))
        print(json.dumps({"receipts": result["receipts"]}, indent=2, sort_keys=True))
        if args.check:
            print(
                "oracle validation only: "
                f"{sum(row['count'] for row in result['receipts'])} generated operation cases, "
                f"{result['invalid_argument_checks']} invalid-argument checks, "
                f"{result['mutation_controls']} mutation controls; "
                f"fixture sha256={hashlib.sha256(raw).hexdigest()}"
            )
        elif mismatches:
            print("receipt differences: " + ", ".join(mismatches), file=sys.stderr)
        return 0
    except (
        AssertionError,
        KeyError,
        TypeError,
        ValueError,
        json.JSONDecodeError,
    ) as error:
        print(f"tls-limb-multiply-oracle: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
