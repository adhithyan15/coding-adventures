"""Opaque content-addressed objects with explicit provider binding.

Pure core/memory imports acquire no filesystem provider. Optional filesystem
and original SHA-1 compatibility APIs load only when explicitly requested.
"""

from __future__ import annotations

from typing import Any

from .core import (
    BackendError,
    CorruptObject,
    Digest,
    HashAlgorithm,
    InvalidDigest,
    MissingObject,
    ObjectBackend,
    ObjectTooLarge,
    VerifiedCAS,
)
from .memory import MemoryBackend

_LEGACY_NAMES = (
    "key_to_hex",
    "hex_to_key",
    "BlobStore",
    "CasError",
    "CasStoreError",
    "CasNotFoundError",
    "CasCorruptedError",
    "CasAmbiguousPrefixError",
    "CasPrefixNotFoundError",
    "CasInvalidPrefixError",
    "ContentAddressableStore",
    "LocalDiskStore",
    "_decode_hex_prefix",
    "Key",
)
__all__ = [
    "Digest",
    "HashAlgorithm",
    "ObjectBackend",
    "VerifiedCAS",
    "MemoryBackend",
    "LinuxFileBackend",
    "FileBackend",
    "InvalidDigest",
    "MissingObject",
    "CorruptObject",
    "BackendError",
    "ObjectTooLarge",
    *_LEGACY_NAMES[:-2],
]


def __getattr__(name: str) -> Any:  # noqa: ANN401
    """Literal lazy imports preserve compatibility without choosing a root."""
    if name == "LinuxFileBackend":
        from .filesystem import LinuxFileBackend

        return LinuxFileBackend
    if name == "FileBackend":
        from .filesystem import FileBackend

        return FileBackend
    if name in _LEGACY_NAMES:
        from . import _legacy

        return getattr(_legacy, name)
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
