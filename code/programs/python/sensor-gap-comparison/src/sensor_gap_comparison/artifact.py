"""Canonical, bounded checkpoint artifact wire operations."""

from __future__ import annotations

import hashlib
import hmac
import json
import math
from typing import Any

MAX_ARTIFACT_BYTES = 32 * 1024
MAX_NESTING_DEPTH = 16
MAX_COLLECTION_ITEMS = 512


def _validate(value: object, *, depth: int = 0) -> None:
    """Bound JSON values before encoding or constructing a returned document."""
    if depth > MAX_NESTING_DEPTH:
        raise ValueError("artifact nesting exceeds the depth limit")
    if value is None or type(value) in (bool, int):
        return
    if type(value) is float:
        if not math.isfinite(value):
            raise ValueError("artifact numbers must be finite")
        return
    if type(value) is str:
        try:
            string_bytes = value.encode("utf-8")
        except UnicodeEncodeError as error:
            raise ValueError("artifact strings must be valid Unicode") from error
        if len(string_bytes) > MAX_ARTIFACT_BYTES:
            raise ValueError("artifact string exceeds the byte limit")
        return
    if type(value) is list:
        if len(value) > MAX_COLLECTION_ITEMS:
            raise ValueError("artifact array exceeds the item limit")
        for item in value:
            _validate(item, depth=depth + 1)
        return
    if type(value) is dict:
        if len(value) > MAX_COLLECTION_ITEMS:
            raise ValueError("artifact object exceeds the item limit")
        for key, item in value.items():
            if type(key) is not str:
                raise ValueError("artifact object keys must be strings")
            _validate(key, depth=depth + 1)
            _validate(item, depth=depth + 1)
        return
    raise ValueError("artifact contains a non-JSON value")


def _pairs_without_duplicates(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("artifact contains a duplicate JSON field")
        result[key] = value
    return result


def _reject_constant(value: str) -> None:
    raise ValueError(f"artifact contains nonfinite number {value}")


def _canonical_bytes(document: dict[str, Any]) -> bytes:
    _validate(document)
    encoded = json.dumps(
        document,
        ensure_ascii=False,
        allow_nan=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")
    if len(encoded) > MAX_ARTIFACT_BYTES:
        raise ValueError("artifact exceeds the 32 KiB byte limit")
    return encoded


def encode_artifact(document: dict[str, Any]) -> bytes:
    """Encode a bounded JSON object as sorted, compact UTF-8 bytes.

    The function is the wire-format slice only: semantic checkpoint fields
    are validated by the completed artifact contract in a later layer.
    """
    if type(document) is not dict:
        raise ValueError("artifact root must be an object")
    return _canonical_bytes(document)


def read_artifact(data: bytes, *, expected_sha256: str) -> dict[str, Any]:
    """Read exact canonical bytes after bounds and independent digest checks."""
    if type(data) is not bytes:
        raise TypeError("artifact input must be immutable bytes")
    if len(data) > MAX_ARTIFACT_BYTES:
        raise ValueError("artifact exceeds the 32 KiB byte limit")
    if type(expected_sha256) is not str or len(expected_sha256) != 64:
        raise ValueError("expected artifact digest must be a SHA-256 hex string")
    try:
        bytes.fromhex(expected_sha256)
    except ValueError as error:
        message = "expected artifact digest must be a SHA-256 hex string"
        raise ValueError(message) from error
    observed = hashlib.sha256(data).hexdigest()
    if not hmac.compare_digest(observed, expected_sha256.lower()):
        raise ValueError("artifact digest does not match the independent expectation")
    try:
        document = json.loads(
            data.decode("utf-8"),
            object_pairs_hook=_pairs_without_duplicates,
            parse_constant=_reject_constant,
        )
    except (UnicodeError, json.JSONDecodeError, RecursionError) as error:
        raise ValueError("artifact is not valid bounded JSON") from error
    if type(document) is not dict:
        raise ValueError("artifact root must be an object")
    _validate(document)
    if _canonical_bytes(document) != data:
        raise ValueError("artifact bytes are not canonical")
    return document
