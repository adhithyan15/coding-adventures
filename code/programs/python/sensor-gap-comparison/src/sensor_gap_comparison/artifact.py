"""Canonical, bounded checkpoint artifact wire operations."""

from __future__ import annotations

from typing import Any

MAX_ARTIFACT_BYTES = 32 * 1024


def encode_artifact(document: dict[str, Any]) -> bytes:
    """Encode a canonical artifact document within the byte limit."""
    raise NotImplementedError


def read_artifact(data: bytes, *, expected_sha256: str) -> dict[str, Any]:
    """Read canonical bytes only when their independently supplied digest agrees."""
    raise NotImplementedError
