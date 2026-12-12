"""KILN08: admit opaque products through explicitly supplied byte services.

The two gates are deliberately separate. First admit *all* metadata without
reading a product or touching the store. Then verify each bounded byte string,
insert it, and independently retrieve it. Only a fully verified immutable tuple
escapes. Earlier inserts can remain unreferenced after failure: deleting a
shared content-addressed object would require authority this consumer lacks.

Names are labels, not paths. A consumer may bind memory, file-like objects or a
native adapter, but this module neither chooses nor imports a host backend.
These hand-written protocols are an explicit generation gap, not a sandbox or
evidence of actual browser-runtime qualification. Native exit/receipt admission,
exact transport-name correspondence and final result publication belong to the
application boundary; possession of some output bytes proves none of those.
"""

from __future__ import annotations

from collections.abc import Iterable
from dataclasses import dataclass
from typing import Protocol

from coding_adventures_content_addressable_storage import Digest, HashAlgorithm


@dataclass(frozen=True, slots=True)
class ExpectedOutput:
    """One caller-admitted output identity, still subject to local validation."""

    name: str
    size: int
    digest: Digest


@dataclass(frozen=True, slots=True)
class StoredOutput:
    """Availability checked at ingestion time, not a durable/cache guarantee."""

    name: str
    size: int
    digest: Digest


@dataclass(frozen=True, slots=True)
class OutputLimits:
    """Explicit budgets; zero permits an empty set or an empty product."""

    max_outputs: int
    max_name_bytes: int
    max_output_bytes: int
    max_total_bytes: int


class OutputSource(Protocol):
    """Read only a named product, respecting the given bound at the boundary.

    Return exact immutable bytes; raise KeyError for absence. The implementation
    must bound its own acquisition/allocation, since a consumer cannot undo an
    unbounded allocation already made by a misbehaving provider. This surface
    grants no listing, write, delete or native-handle operation.
    """

    def read(self, logical_name: str, max_bytes: int) -> bytes:
        ...


class BlobCAS(Protocol):
    """Only the two public CAS operations this consumer actually needs."""

    def put(self, data: bytes) -> Digest:
        ...

    def get(self, address: Digest) -> bytes:
        ...


class OutputResultError(ValueError):
    """A safe failure category and optional logical label, never product bytes."""

    def __init__(self, kind: str, name: str | None = None) -> None:
        self.kind, self.name = kind, name
        super().__init__(f"output admission failed: {kind}")


def _metadata(expected, source, cas, algorithm, limits):
    """Bound collection before retaining an extra row, then admit every row.

    Merely having a protocol-shaped object does not make it trustworthy. This
    checks its requested surface; the application still owns attenuation and
    implementation selection. No provider method or hash callable runs here.
    """
    try:
        if type(algorithm) is not HashAlgorithm or type(limits) is not OutputLimits:
            raise ValueError("explicit algorithm and limits required")
        for limit in (limits.max_outputs, limits.max_name_bytes,
                      limits.max_output_bytes, limits.max_total_bytes):
            if type(limit) is not int or limit < 0:
                raise ValueError("limits must be exact nonnegative integers")
        if not all(callable(method) for method in
                   (getattr(source, "read", None), getattr(cas, "put", None),
                    getattr(cas, "get", None))):
            raise ValueError("explicit source and CAS operations required")
        rows, names, total = [], set(), 0
        for row in expected:
            if len(rows) >= limits.max_outputs:
                raise ValueError("output count exceeds limit")
            if type(row) is not ExpectedOutput:
                raise ValueError("expected an immutable output record")
            if (type(row.name) is not str or not row.name
                    or len(row.name) > limits.max_name_bytes
                    or len(row.name.encode("utf-8")) > limits.max_name_bytes
                    or row.name in names):
                raise ValueError("invalid or duplicate logical name")
            if (type(row.size) is not int or row.size < 0
                    or row.size > limits.max_output_bytes):
                raise ValueError("invalid output size")
            total += row.size
            if total > limits.max_total_bytes:
                raise ValueError("aggregate size exceeds limit")
            algorithm.validate(row.digest)
            names.add(row.name)
            rows.append(row)
        return tuple(sorted(rows, key=lambda row: row.name))
    except Exception as error:
        raise OutputResultError("invalid_metadata") from error


def _matches(data, row, algorithm, kind):
    """Hash actual immutable bytes rather than trusting transport/store facts."""
    if type(data) is not bytes or len(data) != row.size:
        raise OutputResultError(kind, row.name)
    try:
        address = algorithm.digest(data)
    except Exception as error:
        raise OutputResultError(kind, row.name) from error
    if address != row.digest:
        raise OutputResultError(kind, row.name)


def store_outputs(
    expected: Iterable[ExpectedOutput],
    source: OutputSource,
    cas: BlobCAS,
    algorithm: HashAlgorithm,
    limits: OutputLimits,
) -> tuple[StoredOutput, ...]:
    """Verify all products and return sorted rows, or raise without a result.

    Each admitted name receives exactly one bounded source read. CAS insertion
    must report the expected identity; a separate read must reproduce the exact
    original bytes and independently hash correctly. Even a colliding provider
    cannot substitute different bytes at readback. This is availability at the
    instant of verification, not a transaction or a promise of future retention.
    """
    rows = _metadata(expected, source, cas, algorithm, limits)
    stored = []
    for row in rows:
        try:
            data = source.read(row.name, row.size)
        except KeyError as error:
            raise OutputResultError("source_missing", row.name) from error
        except Exception as error:
            raise OutputResultError("source_failure", row.name) from error
        _matches(data, row, algorithm, "content_mismatch")
        try:
            address = cas.put(data)
        except Exception as error:
            raise OutputResultError("cas_failure", row.name) from error
        if type(address) is not Digest or address != row.digest:
            raise OutputResultError("cas_identity", row.name)
        try:
            readback = cas.get(address)
        except Exception as error:
            raise OutputResultError("cas_failure", row.name) from error
        _matches(readback, row, algorithm, "readback_mismatch")
        if readback != data:
            raise OutputResultError("readback_mismatch", row.name)
        stored.append(StoredOutput(row.name, row.size, row.digest))
    return tuple(stored)
