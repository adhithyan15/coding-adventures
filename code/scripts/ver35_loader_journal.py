"""Validate a finite preloaded parser source journal, not its producer (VER35bc).

SourceMap contents are not a request log. This independent data contract models
four parser-loader operations against a closed source map. It does not cover
metadata/sysroot/native-library I/O or authenticate any compiler execution.
The reusable receiver acquires no host services, paths or default backend.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass

from ver35_json import JSONError, decode_json
from ver35_source_map import PROFILES

MAX_BYTES, MAX_SOURCE, MAX_REQUESTS = 256 * 1024, 8 * 1024 * 1024, 1024
ROLE_PATHS = {
    "fixed-fixture": {"root": "/input/source-fixture.rs", "module": "/input/source_module.rs"},
    "core-alloc-v1": {"root": "/input/codec/src/lib.rs", "module": "/input/codec/src/capabilities.rs"},
}
CONTEXT = {"schema": "ver35-preloaded-source-loader-v1", "scope": "parser-file-loader-only",
           "compiler_commit": "0ef1bc386059596dada8fb65b50425aab2ea637a", "working_directory": "/",
           "path_policy": "exact-preloaded-map-v1", "binary_policy": "deny-all", "snapshot": "after-run",
           "metadata_loader": "not-covered", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated",
           "semantic_completeness": "not-established"}


class LoaderJournalError(Exception):
    """Fixed refusal without source, producer paths, messages or caller values."""


def _fields(value, keys):
    if type(value) is not dict or set(value) != set(keys):
        raise LoaderJournalError("loader journal fields are unsupported")


def _identity(value):
    if (type(value["length"]) is not int or not 0 <= value["length"] <= MAX_SOURCE
            or type(value["sha256"]) is not str or re.fullmatch(r"[0-9a-f]{64}", value["sha256"]) is None):
        raise LoaderJournalError("loader journal source identity is unsupported")
    return {"length": value["length"], "sha256": value["sha256"]}


def _sources(sources, paths):
    if type(sources) is not dict or any(type(key) is not str for key in sources) or set(sources) != set(paths):
        raise LoaderJournalError("loader journal expected source mapping is unsupported")
    identities = {}
    for path in paths:
        raw = sources[path]
        if type(raw) is not bytes or len(raw) > MAX_SOURCE:
            raise LoaderJournalError("loader journal expected source exceeds bounds")
        try:
            raw.decode("utf-8")
        except UnicodeError:
            raise LoaderJournalError("loader journal expected source UTF-8 is unsupported") from None
        # FileLoader serves original text before rustc's normalization. Hashing
        # normalized strings here would confuse BOM/CRLF correspondence.
        identities[path] = {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}
    return identities


@dataclass(frozen=True)
class LoaderRequest:
    index: int
    operation: str
    target: str
    result: str


def _request(row, index, expected):
    _fields(row, ("index", "operation", "target", "result", "length", "sha256"))
    if type(row["index"]) is not int or row["index"] != index:
        raise LoaderJournalError("loader journal request indices are unsupported")
    operation, target, result = row["operation"], row["target"], row["result"]
    if type(operation) is not str or type(target) is not str:
        raise LoaderJournalError("loader journal request operation is unsupported")
    if operation == "text" and target in expected:
        wanted = "served"
        if _identity(row) != expected[target]:
            raise LoaderJournalError("loader journal served bytes differ")
    else:
        if row["length"] is not None or row["sha256"] is not None:
            raise LoaderJournalError("loader journal non-text identity is unsupported")
        if operation == "text" and target == "other" or operation == "binary" and target in (*expected, "other"):
            wanted = "denied"
        elif operation == "exists" and target in (*expected, "other"):
            wanted = "absent" if target == "other" else "present"
        elif operation == "cwd" and target == "none":
            wanted = "fixed"
        else:
            raise LoaderJournalError("loader journal request combination is unsupported")
    if type(result) is not str or result != wanted:
        raise LoaderJournalError("loader journal request result differs")
    return LoaderRequest(index, operation, target, result)


@dataclass(frozen=True)
class LoaderJournal:
    profile: str
    requests: tuple[LoaderRequest, ...]
    budget_exceeded: bool
    canonical: bytes

    def describe(self):
        return {"schema": "ver35-source-loader-journal-diagnostic-v1", "profile": self.profile,
                "identity": {"length": len(self.canonical), "sha256": hashlib.sha256(self.canonical).hexdigest()},
                "recorded_request_count": len(self.requests), "budget_exceeded": self.budget_exceeded,
                "served_text_count": sum(row.operation == "text" and row.result == "served" for row in self.requests),
                "denied_read_count": sum(row.result == "denied" for row in self.requests),
                "other_existence_count": sum(row.operation == "exists" and row.target == "other" for row in self.requests),
                "cwd_count": sum(row.operation == "cwd" for row in self.requests),
                "producer_origin": "not-authenticated", "parser_read_scope": "journal-data-only",
                "metadata_loader": "not-covered", "source_loader_completeness": "not-established",
                "semantic_completeness": "not-established", "dependency_completeness": "not-established",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_loader_journal(payload, *, profile, sources):
    if type(profile) is not str or profile not in ROLE_PATHS:
        raise LoaderJournalError("loader journal profile is unsupported")
    crate, paths = PROFILES[profile]
    expected = _sources(sources, paths)
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=8, max_nodes=100000)
    except JSONError:
        raise LoaderJournalError("loader journal JSON is unsupported") from None
    context = CONTEXT | {"profile": profile, "crate_name": crate}
    _fields(value, context.keys() | {"sources", "requests", "budget_exceeded"})
    if any(type(value[key]) is not str or value[key] != wanted for key, wanted in context.items()):
        raise LoaderJournalError("loader journal context differs")
    if type(value["sources"]) is not list or len(value["sources"]) != len(paths):
        raise LoaderJournalError("loader journal source array is unsupported")
    for row, path in zip(value["sources"], paths, strict=True):
        _fields(row, ("path", "length", "sha256"))
        if row["path"] != path or _identity(row) != expected[path]:
            raise LoaderJournalError("loader journal source correspondence differs")
    rows = value["requests"]
    if type(rows) is not list or len(rows) > MAX_REQUESTS:
        raise LoaderJournalError("loader journal request count exceeds bounds")
    roles = {role: expected[path] for role, path in ROLE_PATHS[profile].items()}
    requests = tuple(_request(row, index, roles) for index, row in enumerate(rows))
    budget = value["budget_exceeded"]
    if type(budget) is not bool or budget and len(rows) != MAX_REQUESTS:
        raise LoaderJournalError("loader journal budget prefix is unsupported")
    canonical = (json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True) + "\n").encode()
    if payload != canonical:
        raise LoaderJournalError("loader journal bytes are not canonical")
    return LoaderJournal(profile, requests, budget, canonical)


def require_preloaded_reads(payload, *, profile, sources):
    journal = decode_loader_journal(payload, profile=profile, sources=sources)
    loaded = {row.target for row in journal.requests if row.operation == "text" and row.result == "served"}
    if (journal.budget_exceeded or any(row.result == "denied" for row in journal.requests)
            or loaded != {"root", "module"} or not any(row.operation == "cwd" for row in journal.requests)):
        raise LoaderJournalError("loader journal preloaded read predicate is unsatisfied")
    return journal
