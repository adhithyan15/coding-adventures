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
    assert encoded == json.dumps(document, sort_keys=True, separators=(",", ":")).encode()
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
    prefix = encode_artifact(fixed)[:-2]
    tail = '"' + ("x" * (MAX_ARTIFACT_BYTES - len(prefix) - 2)) + '"}'
    exact = prefix + tail.encode()
    assert len(exact) == MAX_ARTIFACT_BYTES
    assert len(encode_artifact(json.loads(exact))) <= MAX_ARTIFACT_BYTES

    one_over = exact + b" "
    with pytest.raises(ValueError, match="32 KiB"):
        read_artifact(one_over, expected_sha256=hashlib.sha256(one_over).hexdigest())
