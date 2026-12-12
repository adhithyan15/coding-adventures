"""Pure CAS02 bytes and content identities, with explicitly bound providers.

An address supplies neither a filesystem path nor execution authority. The
consumer independently chooses the hash provider and narrow storage backend.
"""

from __future__ import annotations

import re
from collections.abc import Callable
from dataclasses import dataclass
from typing import Protocol

_NAME = re.compile(r"[a-z][a-z0-9_-]{0,31}\Z")
_HEX = re.compile(r"(?:[0-9a-f]{2}){1,64}\Z")


class _ObjectError(Exception):
    """Marker for typed failures that the facade preserves unchanged."""


class InvalidDigest(_ObjectError, ValueError):
    """Invalid address, algorithm, payload type or provider output."""


class MissingObject(_ObjectError, KeyError):
    """The selected backend reported an absent address."""

    def __init__(self, address: Digest) -> None:
        self.address = address
        super().__init__(f"object missing: {address.algorithm}:{address.hex}")


class CorruptObject(_ObjectError, ValueError):
    """Stored bytes violate the address or exact-content obligation."""

    def __init__(self, address: Digest) -> None:
        self.address = address
        super().__init__(f"object corrupt: {address.algorithm}:{address.hex}")


class BackendError(_ObjectError, OSError):
    """A provider operation failed, retaining its original cause."""

    def __init__(self, message: str, cause: Exception | None = None) -> None:
        super().__init__(message)
        self.__cause__ = cause


class ObjectTooLarge(_ObjectError, ValueError):
    """The explicit size bound of a selected backend was exceeded."""

    def __init__(self, size: int, limit: int) -> None:
        self.size, self.limit = size, limit
        super().__init__(f"object size {size} exceeds backend limit {limit}")


def _algorithm_name(name: str) -> None:
    if not isinstance(name, str) or not _NAME.fullmatch(name):
        raise InvalidDigest("algorithm must be a canonical lowercase identifier")


@dataclass(frozen=True, slots=True)
class Digest:
    """An immutable algorithm-qualified digest, never an authority grant."""

    algorithm: str
    value: bytes

    def __post_init__(self) -> None:
        _algorithm_name(self.algorithm)
        if type(self.value) is not bytes or not 1 <= len(self.value) <= 64:
            raise InvalidDigest("digest must contain 1 through 64 immutable bytes")

    @property
    def hex(self) -> str:
        """Canonical lowercase hexadecimal representation."""
        return self.value.hex()

    @classmethod
    def from_hex(cls, algorithm: str, text: str) -> Digest:
        """Reject uppercase, odd, whitespace or overlong encoding."""
        if not isinstance(text, str) or not _HEX.fullmatch(text):
            raise InvalidDigest("digest encoding must be canonical lowercase hex")
        return cls(algorithm, bytes.fromhex(text))


@dataclass(frozen=True, slots=True)
class HashAlgorithm:
    """An explicit provider required to be deterministic and pure."""

    name: str
    digest_size: int
    hash_bytes: Callable[[bytes], bytes]

    def __post_init__(self) -> None:
        _algorithm_name(self.name)
        if type(self.digest_size) is not int or not 1 <= self.digest_size <= 64:
            raise InvalidDigest("digest size must be an integer from 1 through 64")
        if not callable(self.hash_bytes):
            raise InvalidDigest("a hash provider must be supplied explicitly")

    def digest(self, data: bytes) -> Digest:
        """Hash opaque immutable bytes and validate the provider result."""
        if type(data) is not bytes:
            raise InvalidDigest("object payload must be exact immutable bytes")
        try:
            value = self.hash_bytes(data)
        except Exception as error:
            raise InvalidDigest("hash provider failed") from error
        if type(value) is not bytes or len(value) != self.digest_size:
            raise InvalidDigest("hash provider returned the wrong type or size")
        return Digest(self.name, value)

    def validate(self, address: Digest) -> None:
        """Reject selection mismatches before any backend operation."""
        if (
            type(address) is not Digest
            or address.algorithm != self.name
            or len(address.value) != self.digest_size
        ):
            raise InvalidDigest("address does not match the selected hash algorithm")


class ObjectBackend(Protocol):
    """The complete authority the facade accepts; no path/list/delete API.

    Missing reads raise KeyError. Insertion returns actual stored bytes and
    never replaces an addressed object. Backends supply persistence semantics;
    they do not acquire permissions by implementing this interface.
    """

    def read(self, address: Digest) -> bytes:
        """Return bytes, or raise KeyError for absence."""
        ...

    def put_if_absent(self, address: Digest, data: bytes) -> bytes:
        """Return actual new/existing bytes without replacing the object."""
        ...


class VerifiedCAS:
    """Content verification over one explicitly chosen backend and algorithm."""

    def __init__(self, backend: ObjectBackend, algorithm: HashAlgorithm) -> None:
        if type(algorithm) is not HashAlgorithm:
            raise InvalidDigest("an explicit HashAlgorithm is required")
        if not callable(getattr(backend, "read", None)) or not callable(
            getattr(backend, "put_if_absent", None)
        ):
            raise BackendError("backend does not implement the object protocol")
        self._backend, self._algorithm = backend, algorithm

    def _verified(self, address: Digest, data: bytes) -> bytes:
        if type(data) is not bytes or self._algorithm.digest(data) != address:
            raise CorruptObject(address)
        return data

    def put(self, data: bytes) -> Digest:
        """Verify new and existing stored bytes, including collision cases."""
        address = self._algorithm.digest(data)
        try:
            stored = self._backend.put_if_absent(address, data)
        except _ObjectError:
            raise
        except Exception as error:
            raise BackendError("object insertion failed", error) from error
        self._verified(address, stored)
        if stored != data:
            raise CorruptObject(address)
        return address

    def get(self, address: Digest) -> bytes:
        """Check selection before delegation and verify every returned byte."""
        self._algorithm.validate(address)
        try:
            data = self._backend.read(address)
        except _ObjectError:
            raise
        except KeyError as error:
            raise MissingObject(address) from error
        except Exception as error:
            raise BackendError("object read failed", error) from error
        return self._verified(address, data)
