"""Immutable model/checkpoint parts over explicit streams and staged publication.

Local paths and cloud SDKs belong to selected consumer adapters. The same core
can page verified weights from memory, a file grant or an object-store grant.
Provider scope, authenticity and atomicity are separate adapter obligations.
"""

import re
from collections.abc import Iterator
from contextlib import closing
from dataclasses import dataclass
from hashlib import sha256
from typing import ContextManager, Protocol

CHUNK_BYTES = 65536
MAX_CHUNKS = 65536


@dataclass(frozen=True)
class Part:
    name: str
    digest: str
    size: int

    def __post_init__(self):
        if (
            type(self.name) is not str
            or not 1 <= len(self.name) <= 128
            or not re.fullmatch(r"[A-Za-z0-9._-]+", self.name)
            or self.name in (".", "..")
            or type(self.digest) is not str
            or len(self.digest) != 64
            or not re.fullmatch("[0-9a-f]{64}", self.digest)
            or type(self.size) is not int
            or not 1 <= self.size <= 64 * 1024 * 1024
        ):
            raise ValueError("invalid bounded immutable part")


@dataclass(frozen=True)
class Artifact:
    parts: tuple[Part, ...]

    def __post_init__(self):
        if (
            type(self.parts) is not tuple
            or not 1 <= len(self.parts) <= 16
            or any(type(p) is not Part for p in self.parts)
            or len({p.name for p in self.parts}) != len(self.parts)
            or sum(p.size for p in self.parts) > 256 * 1024 * 1024
        ):
            raise ValueError("invalid closed artifact descriptor")


def _version(value):
    if type(value) is not str or not 1 <= len(value) <= 256:
        raise ValueError("invalid opaque publication version")


@dataclass(frozen=True)
class Snapshot:
    artifact: Artifact
    version: str

    def __post_init__(self):
        if type(self.artifact) is not Artifact:
            raise ValueError("complete artifact descriptor required")
        _version(self.version)


class Reader(Protocol):
    """Already-scoped immutable reader; identifiers are never interpreted as paths."""

    def open(self, part: Part) -> ContextManager[Iterator[bytes]]: ...


class Upload(Protocol):
    """Private staging only; commit must validate and conditionally publish all parts."""

    def write(self, name: str, chunk: bytes) -> None: ...
    def commit(self) -> Snapshot: ...


class Publisher(Protocol):
    """An attenuated destination, not a bucket/filesystem/service container.

    Exit without commit preserves failed evidence per the backend's policy and
    releases handles. expected_version=None requires a never-published target.
    A stale version must fail; a deleted/corrupt existing head is not fresh.
    """

    def stage(self, artifact: Artifact, expected_version: str | None) -> ContextManager[Upload]: ...


def _chunks(part, reader):
    if type(part) is not Part or not callable(getattr(reader, "open", None)):
        raise ValueError("explicit part and scoped reader required")
    digest, size, complete = sha256(), 0, False
    with reader.open(part) as stream:
        for count, chunk in enumerate(stream, 1):
            if count > MAX_CHUNKS or type(chunk) is not bytes or not 1 <= len(chunk) <= CHUNK_BYTES:
                raise ValueError("invalid or excessive stream chunks")
            size += len(chunk)
            if size > part.size:
                raise ValueError("stream exceeded declared part length")
            digest.update(chunk)
            yield chunk  # Consumers may only buffer or write unpublished staging.
        complete = True
    if not complete or size != part.size or digest.hexdigest() != part.digest:
        raise ValueError("incomplete or changed immutable part")


def fetch(part: Part, reader: Reader) -> bytes:
    """Materialize one bounded part; no byte is returned before complete verification."""
    with closing(_chunks(part, reader)) as chunks:
        return b"".join(chunks)


def transfer(
    artifact: Artifact, reader: Reader, publisher: Publisher, *, expected_version: str | None
) -> Snapshot:
    """Stream into private staging; publish exactly once after every hash matches.

    No provider is discovered, no native default exists, and no exception triggers
    retry or fallback. A provider must honour the conditional publication contract;
    these checks cannot make a dishonest storage service atomic or truthful.
    """
    if (
        type(artifact) is not Artifact
        or not callable(getattr(reader, "open", None))
        or not callable(getattr(publisher, "stage", None))
    ):
        raise ValueError("explicit artifact, reader and publisher bindings required")
    if expected_version is not None:
        _version(expected_version)
    result = None
    with publisher.stage(artifact, expected_version) as writer:
        for part in artifact.parts:
            with closing(_chunks(part, reader)) as chunks:
                for chunk in chunks:
                    writer.write(part.name, chunk)
        result = writer.commit()
    if type(result) is not Snapshot or result.artifact != artifact:
        raise ValueError("incomplete transfer or publication receipt differs")
    return result
