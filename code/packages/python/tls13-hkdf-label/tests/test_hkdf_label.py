"""Public API replay against the canonical RFC-framed corpus."""

import json
from collections.abc import Callable
from pathlib import Path

import pytest

from coding_adventures_tls13_hkdf_label import (
    HkdfLabel,
    HkdfLabelError,
    HkdfLabelErrorCode,
)

CORPUS = (
    Path(__file__).parents[3]
    / "rust"
    / "tls13-hkdf-label"
    / "tests"
    / "fixtures"
    / "cases.json"
)
ERROR_NAMES = {
    "EmptyLabel": HkdfLabelErrorCode.EMPTY_LABEL,
    "LabelTooLong": HkdfLabelErrorCode.LABEL_TOO_LONG,
    "ContextTooLong": HkdfLabelErrorCode.CONTEXT_TOO_LONG,
}


def _corpus() -> dict:
    """Read the one canonical source; do not keep a Python copy."""
    cases = json.loads(CORPUS.read_text(encoding="utf-8"))
    assert cases["schema"] == "tls13-hkdf-label-corpus-v1"
    assert cases["normative_baseline"] == "RFC 9846 §7.1"
    return cases


def _assert_exact(actual: bytes, expected: bytes) -> None:
    """Fail closed when the replay output differs from the canonical bytes."""
    if actual != expected:
        raise AssertionError("encoded bytes differ from canonical expected bytes")


@pytest.mark.parametrize("case", _corpus()["valid_cases"], ids=lambda case: case["id"])
def test_public_api_matches_canonical_bytes(case: dict) -> None:
    """Call the package API and compare every corpus byte exactly."""
    value = HkdfLabel.create(
        case["output_length"],
        bytes.fromhex(case["label_hex"]),
        bytes.fromhex(case["context_hex"]),
    )
    assert value.output_length == case["output_length"]
    assert value.label == bytes.fromhex(case["label_hex"])
    assert value.context == bytes.fromhex(case["context_hex"])
    expected = bytes.fromhex(case["expected_hex"])
    assert value.encoded_len == len(expected)
    output = memoryview(bytearray([0xA5]) * (len(expected) + 3))
    written = value.encode_into(output)
    assert written == len(expected)
    _assert_exact(bytes(output[:written]), expected)
    assert bytes(output[written:]) == bytes([0xA5]) * 3


@pytest.mark.parametrize(
    "case", _corpus()["invalid_cases"], ids=lambda case: case["id"]
)
def test_public_api_rejects_canonical_invalid_fields(case: dict) -> None:
    """Map corpus-level constructor errors to Python stable categories."""
    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel.create(
            case["output_length"],
            bytes.fromhex(case["label_hex"]),
            bytes.fromhex(case["context_hex"]),
        )
    assert caught.value.code is ERROR_NAMES[case["expected_error"]]


def test_short_output_is_atomic_and_exact_capacity_succeeds() -> None:
    """Short output leaves sentinels intact; exact capacity writes all bytes."""
    value = HkdfLabel.create(0x1234, b"key", b"\x00\xff")
    expected = bytes.fromhex("123409746c733133206b65790200ff")
    short = bytearray([0xA5]) * (value.encoded_len - 1)
    with pytest.raises(HkdfLabelError) as caught:
        value.encode_into(memoryview(short))
    assert caught.value.code is HkdfLabelErrorCode.OUTPUT_TOO_SMALL
    assert short == bytearray([0xA5]) * len(short)
    exact = bytearray(value.encoded_len)
    assert value.encode_into(memoryview(exact)) == len(expected)
    assert bytes(exact) == expected


def test_output_mutation_controls_detect_each_wire_field() -> None:
    """Mutating fields, endianness, or framing length fails exact comparison."""
    value = HkdfLabel.create(0x1234, b"key", b"\x00\xff")
    expected = bytearray.fromhex("123409746c733133206b65790200ff")
    mutations = {
        "length-high": 0,
        "length-low": 1,
        "label-length": 2,
        "prefix": 3,
        "caller-label": 9,
        "context-length": 12,
        "context": 13,
    }
    for field, offset in mutations.items():
        actual = bytearray(expected)
        actual[offset] ^= 1
        with pytest.raises(AssertionError, match="canonical expected bytes"):
            _assert_exact(bytes(actual), bytes(expected))
        assert actual[offset] != expected[offset], field
    wrong_endian = bytearray(expected)
    wrong_endian[0], wrong_endian[1] = wrong_endian[1], wrong_endian[0]
    for malformed in (wrong_endian, expected[:-1], expected + b"\x00"):
        with pytest.raises(AssertionError, match="canonical expected bytes"):
            _assert_exact(bytes(malformed), bytes(expected))
    output = bytearray(value.encoded_len)
    value.encode_into(memoryview(output))
    _assert_exact(bytes(output), bytes(expected))


@pytest.mark.parametrize(
    "factory",
    [
        lambda b: memoryview(bytes(b)),
        lambda b: memoryview(b)[::2],
        lambda b: memoryview(b).cast("b"),
        lambda b: memoryview(b).cast("c"),
        lambda b: memoryview(b).cast("H"),
    ],
)
def test_invalid_buffers_fail_before_mutation(
    factory: Callable[[bytearray], memoryview],
) -> None:
    """Unsupported mutability, stride, and formats never partially write."""
    value = HkdfLabel.create(0, b"x", b"")
    raw = bytearray([0xA5] * 32)
    before = bytes(raw)
    with pytest.raises(HkdfLabelError) as caught:
        value.encode_into(factory(raw))
    assert caught.value.code is HkdfLabelErrorCode.INVALID_OUTPUT_BUFFER
    assert bytes(raw) == before


def test_released_view_and_non_view_are_rejected() -> None:
    """Released and non-memoryview output objects receive the same typed error."""
    value = HkdfLabel.create(0, b"x", b"")
    view = memoryview(bytearray(32))
    view.release()
    for output in (view, bytearray(32)):
        with pytest.raises(HkdfLabelError) as caught:
            value.encode_into(output)  # type: ignore[arg-type]
        assert caught.value.code is HkdfLabelErrorCode.INVALID_OUTPUT_BUFFER


@pytest.mark.parametrize("length", [-1, 65536, True, 1.0, "1"])
def test_output_length_requires_exact_u16_integer(length: object) -> None:
    """Booleans and coercible values are not integer output lengths."""
    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel.create(length, b"x", b"")  # type: ignore[arg-type]
    assert caught.value.code is HkdfLabelErrorCode.INVALID_OUTPUT_LENGTH


@pytest.mark.parametrize("label", [bytearray(b"x"), "x", memoryview(b"x")])
def test_label_requires_exact_bytes(label: object) -> None:
    """Bytes-like and text values are not silently coerced."""
    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel.create(0, label, b"")  # type: ignore[arg-type]
    assert caught.value.code is HkdfLabelErrorCode.INVALID_LABEL


@pytest.mark.parametrize("context", [bytearray(b"x"), "x", memoryview(b"x")])
def test_context_requires_exact_bytes(context: object) -> None:
    """Context has the same exact-bytes policy as the label."""
    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel.create(0, b"x", context)  # type: ignore[arg-type]
    assert caught.value.code is HkdfLabelErrorCode.INVALID_CONTEXT


def test_direct_construction_cannot_bypass_validation() -> None:
    """The constructor and factory share one validation path."""
    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel(0, b"", b"")
    assert caught.value.code is HkdfLabelErrorCode.EMPTY_LABEL
    assert HkdfLabel(0, b"x", b"") == HkdfLabel.create(0, b"x", b"")


def test_competing_type_errors_follow_declared_precedence() -> None:
    """Output length is validated before label and context types."""
    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel.create(True, "bad", "bad")  # type: ignore[arg-type]
    assert caught.value.code is HkdfLabelErrorCode.INVALID_OUTPUT_LENGTH
    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel.create(0, "bad", "bad")  # type: ignore[arg-type]
    assert caught.value.code is HkdfLabelErrorCode.INVALID_LABEL


def test_integer_and_bytes_subclasses_are_rejected() -> None:
    """Input exact-type policy rejects subclasses rather than coercing them."""

    class OutputLength(int):
        pass

    class Label(bytes):
        pass

    class Context(bytes):
        pass

    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel.create(OutputLength(0), b"x", b"")
    assert caught.value.code is HkdfLabelErrorCode.INVALID_OUTPUT_LENGTH
    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel.create(0, Label(b"x"), b"")
    assert caught.value.code is HkdfLabelErrorCode.INVALID_LABEL
    with pytest.raises(HkdfLabelError) as caught:
        HkdfLabel.create(0, b"x", Context(b""))
    assert caught.value.code is HkdfLabelErrorCode.INVALID_CONTEXT
