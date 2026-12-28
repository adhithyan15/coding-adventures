"""Owned synthetic checks for canonical artifact transport."""

from __future__ import annotations

import hashlib
import json

import pytest

from sensor_gap_comparison.artifact import (
    MAX_ARTIFACT_BYTES,
    encode_artifact,
    read_artifact,
)


def _owned_document(payload: str = "synthetic fixture") -> dict:
    """Use only caller-owned data; no public corpus enters this contract test."""
    return {
        "kind": "sensor-gap-artifact-test-v1",
        "fixture": {"source": "owned-synthetic", "payload": payload},
    }


def test_encoding_is_canonical_and_readback_uses_independent_digest():
    document = _owned_document()
    encoded = encode_artifact(document)
    digest = hashlib.sha256(encoded).hexdigest()

    assert encoded == encode_artifact(document)
    expected = json.dumps(document, sort_keys=True, separators=(",", ":")).encode()
    assert encoded == expected
    assert read_artifact(encoded, expected_sha256=digest) == document


def test_canonical_emission_matches_json_for_escapes_unicode_and_numbers():
    document = {
        "α": 'quote " slash \\ controls \b\f\n\r\t\x01 braces {} []',
        "numbers": [True, None, -0.0, 1e20, 1e-8, -123456, 1.25],
    }
    encoded = encode_artifact(document)
    expected = json.dumps(
        document,
        ensure_ascii=False,
        allow_nan=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")
    assert encoded == expected
    assert read_artifact(
        encoded, expected_sha256=hashlib.sha256(encoded).hexdigest()
    ) == document


def test_readback_rejects_digest_mismatch_and_noncanonical_bytes():
    encoded = encode_artifact(_owned_document())
    with pytest.raises(ValueError, match="digest"):
        read_artifact(encoded, expected_sha256="0" * 64)

    noncanonical = json.dumps(_owned_document(), indent=2).encode()
    with pytest.raises(ValueError, match="canonical"):
        read_artifact(
            noncanonical, expected_sha256=hashlib.sha256(noncanonical).hexdigest()
        )


def test_readback_rejects_duplicate_json_fields_even_when_rehashed():
    duplicated = b'{"fixture":{},"fixture":{},"kind":"sensor-gap-artifact-test-v1"}'
    with pytest.raises(ValueError, match="duplicate"):
        read_artifact(
            duplicated, expected_sha256=hashlib.sha256(duplicated).hexdigest()
        )


def test_exact_size_is_accepted_and_one_byte_over_is_rejected():
    fixed = {"kind": "sensor-gap-artifact-test-v1", "fixture": {"payload": ""}}
    payload_size = MAX_ARTIFACT_BYTES - len(encode_artifact(fixed))
    exact_document = {
        "kind": fixed["kind"],
        "fixture": {"payload": "x" * payload_size},
    }
    exact = encode_artifact(exact_document)
    assert len(exact) == MAX_ARTIFACT_BYTES
    assert read_artifact(
        exact, expected_sha256=hashlib.sha256(exact).hexdigest()
    ) == exact_document
    with pytest.raises(ValueError, match="32 KiB"):
        encode_artifact(
            {"kind": fixed["kind"], "fixture": {"payload": "x" * (payload_size + 1)}}
        )

    one_over = exact + b" "
    with pytest.raises(ValueError, match="32 KiB"):
        read_artifact(one_over, expected_sha256=hashlib.sha256(one_over).hexdigest())


def test_encoding_rejects_nonfinite_non_json_and_oversized_collections():
    with pytest.raises(ValueError, match="finite"):
        encode_artifact({"value": float("nan")})
    with pytest.raises(ValueError, match="non-JSON"):
        encode_artifact({"value": {1, 2}})
    with pytest.raises(ValueError, match="item limit"):
        encode_artifact({"values": [0] * 513})
    with pytest.raises(ValueError, match="item limit"):
        encode_artifact({index: "x" for index in range(513)})
    with pytest.raises(ValueError, match="keys"):
        encode_artifact({1: "x"})
    with pytest.raises(ValueError, match="strings"):
        encode_artifact({"value": chr(0xD800)})
    with pytest.raises(ValueError, match="byte limit"):
        encode_artifact({"value": "x" * (MAX_ARTIFACT_BYTES + 1)})


def test_readback_rejects_invalid_type_digest_and_non_object_root():
    with pytest.raises(TypeError, match="immutable bytes"):
        read_artifact(bytearray(b"{}"), expected_sha256="0" * 64)
    with pytest.raises(ValueError, match="SHA-256"):
        read_artifact(b"{}", expected_sha256="not-a-digest")
    with pytest.raises(ValueError, match="SHA-256"):
        read_artifact(b"{}", expected_sha256="z" * 64)
    with pytest.raises(ValueError, match="SHA-256"):
        read_artifact(b"{}", expected_sha256=None)
    non_object = b"[]"
    with pytest.raises(ValueError, match="root"):
        read_artifact(
            non_object, expected_sha256=hashlib.sha256(non_object).hexdigest()
        )
    nonfinite = b'{"value":NaN}'
    with pytest.raises(ValueError, match="nonfinite"):
        read_artifact(nonfinite, expected_sha256=hashlib.sha256(nonfinite).hexdigest())


def test_readback_checks_valid_leaf_types_and_rejects_truncation():
    document = {"leaves": [None, False, 0, 2.5, "text"]}
    encoded = encode_artifact(document)
    digest = hashlib.sha256(encoded).hexdigest()
    assert read_artifact(encoded, expected_sha256=digest) == document
    truncated = encoded[:-1]
    with pytest.raises(ValueError, match="JSON"):
        read_artifact(
            truncated, expected_sha256=hashlib.sha256(truncated).hexdigest()
        )


def test_readback_rejects_invalid_utf8_and_excessive_nesting():
    invalid_utf8 = b"\xff"
    with pytest.raises(ValueError, match="JSON"):
        read_artifact(
            invalid_utf8, expected_sha256=hashlib.sha256(invalid_utf8).hexdigest()
        )

    deeply_nested = ('{"v":' * 17 + "0" + "}" * 17).encode()
    with pytest.raises(ValueError, match="depth"):
        read_artifact(
            deeply_nested,
            expected_sha256=hashlib.sha256(deeply_nested).hexdigest(),
        )

    exact_depth = {"leaf": 0}
    for _ in range(15):
        exact_depth = {"nested": exact_depth}
    exact_bytes = encode_artifact(exact_depth)
    assert read_artifact(
        exact_bytes, expected_sha256=hashlib.sha256(exact_bytes).hexdigest()
    ) == exact_depth

    too_deep = {"nested": exact_depth}
    with pytest.raises(ValueError, match="depth"):
        encode_artifact(too_deep)


def test_structural_scan_counts_containers_and_ignores_quoted_delimiters():
    string_document = {"payload": '"{}[],:\\ not structure ' + ("{" * 80)}
    encoded = encode_artifact(string_document)
    assert read_artifact(
        encoded, expected_sha256=hashlib.sha256(encoded).hexdigest()
    ) == string_document

    exact_items = {"items": [0] * 512}
    exact_bytes = encode_artifact(exact_items)
    assert read_artifact(
        exact_bytes, expected_sha256=hashlib.sha256(exact_bytes).hexdigest()
    ) == exact_items

    too_many_array_items = b"[" + b",".join([b"0"] * 513) + b"]"
    with pytest.raises(ValueError, match="array exceeds the item limit"):
        read_artifact(
            too_many_array_items,
            expected_sha256=hashlib.sha256(too_many_array_items).hexdigest(),
        )

    too_many_object_items = (
        b"{" + b",".join(f'"k{index}":0'.encode() for index in range(513)) + b"}"
    )
    with pytest.raises(ValueError, match="object exceeds the item limit"):
        read_artifact(
            too_many_object_items,
            expected_sha256=hashlib.sha256(too_many_object_items).hexdigest(),
        )


def test_structural_scan_rejects_long_number_tokens_before_readback():
    long_number = b'{"value":' + b"1" * 129 + b"}"
    with pytest.raises(ValueError, match="number token"):
        read_artifact(
            long_number, expected_sha256=hashlib.sha256(long_number).hexdigest()
        )

    with pytest.raises(ValueError, match="number limit"):
        encode_artifact({"value": 10**130})

    exact_number = encode_artifact({"value": 10**127})
    assert read_artifact(
        exact_number, expected_sha256=hashlib.sha256(exact_number).hexdigest()
    ) == {"value": 10**127}
    with pytest.raises(ValueError, match="number limit"):
        encode_artifact({"value": 10**128})


def test_structural_scan_rejects_malformed_strings_literals_and_trailing_text():
    malformed_documents = (
        b'{"x":"\\q"}',
        b'{"x":"\\u12xz"}',
        b'{"x":"\\',
        b'{"x":"raw\nline"}',
        b'{"x":"unterminated}',
        b'{"x":',
        b'{"x":tru}',
        b'{"x":?}',
        b'{"x":1} trailing',
    )
    for data in malformed_documents:
        with pytest.raises(ValueError):
            read_artifact(data, expected_sha256=hashlib.sha256(data).hexdigest())
    with pytest.raises(ValueError, match="root"):
        encode_artifact([])


def test_parsed_float_overflow_and_escaped_surrogate_are_rejected():
    overflow = b'{"value":1e999}'
    with pytest.raises(ValueError, match="finite"):
        read_artifact(overflow, expected_sha256=hashlib.sha256(overflow).hexdigest())

    surrogate = b'{"value":"\\ud800"}'
    with pytest.raises(ValueError, match="Unicode"):
        read_artifact(surrogate, expected_sha256=hashlib.sha256(surrogate).hexdigest())
