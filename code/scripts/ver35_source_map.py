"""Compare a bounded local SourceMap snapshot with admitted original bytes.

Pure data correspondence, not a compiler-origin, loader/import/dependency or
effect proof. Expected source admission belongs to the trusted caller. VER35aq.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from itertools import pairwise

from ver35_json import JSONError, decode_json

MAX_BYTES, MAX_DEPTH, MAX_NODES = 64 * 1024, 4, 16384
MAX_SOURCE, MAX_SLOTS = 8 * 1024 * 1024, 4096
PROFILES = {
    "fixed-fixture": ("ver35_source_fixture", ("/input/source-fixture.rs", "/input/source_module.rs")),
    "core-alloc-v1": ("wasm_leb128", ("/input/codec/src/capabilities.rs", "/input/codec/src/lib.rs")),
}
CONTEXT = {
    "schema": "ver35-local-source-map-v1", "scope": "local-text-source-map-snapshot", "snapshot": "after-analysis",
    "compiler_commit": "0ef1bc386059596dada8fb65b50425aab2ea637a", "target": "x86_64-unknown-linux-gnu",
    "edition": "2021", "optimization": "opt-level-0", "panic": "abort", "hash_algorithm": "sha256",
    "normalization": "utf8-bom-crlf-v1", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated",
    "semantic_completeness": "not-established",
}
ROW_FIELDS = frozenset(("index", "kind", "path", "raw_length", "raw_sha256", "normalized_length", "normalized_sha256"))


class SourceMapError(Exception):
    """Fixed refusal without source bytes, producer values or caller paths."""


def _fields(value, keys):
    if type(value) is not dict or set(value) != set(keys):
        raise SourceMapError("source map fields are unsupported")


def _integer(value, maximum):
    if type(value) is not int or not 0 <= value <= maximum:
        raise SourceMapError("source map integer is unsupported")
    return value


def _hash(value):
    if type(value) is not str or re.fullmatch(r"[0-9a-f]{64}", value) is None:
        raise SourceMapError("source map hash is unsupported")
    return value


def _indices(value):
    if type(value) is not list or len(value) > MAX_SLOTS:
        raise SourceMapError("source map index array is unsupported")
    result = tuple(_integer(index, MAX_SLOTS - 1) for index in value)
    if any(left >= right for left, right in pairwise(result)):
        raise SourceMapError("source map indices are not ordered unique")
    return result


@dataclass(frozen=True)
class LocalSource:
    index: int
    path: str
    raw_length: int
    raw_sha256: str
    normalized_length: int
    normalized_sha256: str


@dataclass(frozen=True)
class LocalSourceMap:
    profile: str
    files: tuple[LocalSource, ...]
    unprojected_imported_indices: tuple[int, ...]
    unprojected_virtual_indices: tuple[int, ...]
    canonical: bytes

    def describe(self):
        # Even zero unprojected slots and matching invented data cannot mint
        # authority or establish which compiler/loader produced this snapshot.
        return {"schema": "ver35-source-map-diagnostic-v1", "profile": self.profile,
                "identity": {"sha256": hashlib.sha256(self.canonical).hexdigest(), "length": len(self.canonical)},
                "local_source_count": len(self.files), "unprojected_imported_count": len(self.unprojected_imported_indices),
                "unprojected_virtual_count": len(self.unprojected_virtual_indices),
                "local_source_correspondence": "matched-data-only", "producer_origin": "not-authenticated",
                "source_loader_coverage": "not-established", "compiled_imports": "not-projected",
                "dependency_closure": "not-established", "semantic_completeness": "not-established",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def _source_identities(sources, paths):
    if type(sources) is not dict or any(type(key) is not str for key in sources) or set(sources) != set(paths):
        raise SourceMapError("expected source mapping is unsupported")
    identities = {}
    for path in paths:
        raw = sources[path]
        if type(raw) is not bytes or len(raw) > MAX_SOURCE:
            raise SourceMapError("expected source bytes exceed profile bounds")
        try:
            raw.decode("utf-8")
        except UnicodeError:
            raise SourceMapError("expected source UTF-8 is unsupported") from None
        # Match the pinned compiler algorithm on bytes, never platform newline
        # handling. UTF-8 was checked first; these replacements preserve it.
        normalized = (raw[3:] if raw.startswith(b"\xef\xbb\xbf") else raw).replace(b"\r\n", b"\n")
        identities[path] = (len(raw), hashlib.sha256(raw).hexdigest(), len(normalized), hashlib.sha256(normalized).hexdigest())
    return identities


def decode_source_map(payload, *, profile, sources):
    if type(profile) is not str or profile not in PROFILES:
        raise SourceMapError("source map profile is unsupported")
    crate, paths = PROFILES[profile]
    expected = _source_identities(sources, paths)
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=MAX_DEPTH, max_nodes=MAX_NODES)
    except JSONError:
        raise SourceMapError("source map JSON is unsupported") from None
    context = CONTEXT | {"profile": profile, "crate_name": crate}
    _fields(value, context.keys() | {"files", "unprojected_imported_indices", "unprojected_virtual_indices"})
    if any(type(value[key]) is not str or value[key] != expected for key, expected in context.items()):
        raise SourceMapError("source map context is unsupported")
    if type(value["files"]) is not list or len(value["files"]) != len(paths):
        raise SourceMapError("source map local file set is unsupported")
    files = []
    for row, path in zip(value["files"], paths, strict=True):
        _fields(row, ROW_FIELDS)
        if row["kind"] != "local-text" or row["path"] != path:
            raise SourceMapError("source map local file identity is unsupported")
        source = LocalSource(_integer(row["index"], MAX_SLOTS - 1), path,
                             _integer(row["raw_length"], MAX_SOURCE), _hash(row["raw_sha256"]),
                             _integer(row["normalized_length"], MAX_SOURCE), _hash(row["normalized_sha256"]))
        if (source.raw_length, source.raw_sha256, source.normalized_length, source.normalized_sha256) != expected[path]:
            raise SourceMapError("source map byte correspondence differs")
        files.append(source)
    imported = _indices(value["unprojected_imported_indices"])
    virtual = _indices(value["unprojected_virtual_indices"])
    slots = tuple(source.index for source in files) + imported + virtual
    if len(slots) > MAX_SLOTS or set(slots) != set(range(len(slots))):
        raise SourceMapError("source map slots do not partition the snapshot")
    canonical = (json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True) + "\n").encode()
    if payload != canonical:
        raise SourceMapError("source map bytes are not canonical")
    return LocalSourceMap(profile, tuple(files), imported, virtual, canonical)
