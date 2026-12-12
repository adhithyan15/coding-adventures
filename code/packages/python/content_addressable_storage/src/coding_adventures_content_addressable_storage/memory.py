"""Explicit per-instance in-memory CAS02 backend; no host authority."""

from __future__ import annotations

from .core import Digest, InvalidDigest


class MemoryBackend:
    """An opaque dictionary that never replaces an addressed object."""

    def __init__(self) -> None:
        self._objects: dict[Digest, bytes] = {}

    @staticmethod
    def _address(address: Digest) -> None:
        if type(address) is not Digest:
            raise InvalidDigest("backend address must be a Digest")

    def read(self, address: Digest) -> bytes:
        """KeyError is the protocol's missing-object result."""
        self._address(address)
        return self._objects[address]

    def put_if_absent(self, address: Digest, data: bytes) -> bytes:
        """Return existing bytes for facade verification, without repair."""
        self._address(address)
        if type(data) is not bytes:
            raise InvalidDigest("backend payload must be immutable bytes")
        return self._objects.setdefault(address, data)
