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
