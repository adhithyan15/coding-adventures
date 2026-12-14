"""Consistent callee/import data is not a same-execution or effect receipt.

Two existing receivers independently admit one combined canonical packet.
Only its declared shared context permits an index/hash consistency check;
the owning native producer must later establish its actual invocation. No
host service, configurable policy or capability authority exists here. VER35co.
"""

from __future__ import annotations

import hashlib
import json
from dataclasses import dataclass

import ver35_extern_projection as externs
import ver35_mir_callees as callees
from ver35_json import JSONError, decode_json

CONTEXT = {"schema": "ver35-callee-import-context-v1", "scope": "single-context-callee-import-data",
           "profile": "core-alloc-v1", "context_relation": "single-compiler-context-data",
           "capability_verdict": "not-evaluated", "eligibility": "not-evaluated", "semantic_completeness": "not-established"}
MAX_BYTES, MAX_DEPTH, MAX_NODES = 512*1024, 18, 100000


class CalleeContextError(Exception):
    """Fixed refusal without caller symbols, aliases, source or private paths."""


def _canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii")+b"\n"


@dataclass(frozen=True)
class CalleeImportContext:
    callees: callees.CalleeProjection
    extern_projection: externs.ExternProjection
    canonical: bytes

    def describe(self):
        referenced = {row.index for row in self.callees.mir.external_crates}
        return {"schema": "ver35-callee-import-context-diagnostic-v1", "scope": "consistent-structural-context-data-only",
                "identity": {"length": len(self.canonical), "sha256": hashlib.sha256(self.canonical).hexdigest()},
                "callees": self.callees.describe(), "extern_projection": self.extern_projection.describe(),
                "local_inventory_correspondence": "exact-canonical-data",
                "crate_table_correspondence": "reported-reference-subset-data",
                "loaded_unreferenced_crate_count": sum(row.index not in referenced for row in self.extern_projection.crates),
                "same_execution": "not-established", "producer_origin": "not-authenticated", "source_binding": "not-established",
                "metadata_binding": "not-established", "effect_closure": "not-established", "semantic_completeness": "not-established",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_context(payload):
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=MAX_DEPTH, max_nodes=MAX_NODES)
    except JSONError:
        raise CalleeContextError("callee/import context JSON refused") from None
    if type(value) is not dict or set(value) != CONTEXT.keys() | {"callees", "extern_projection"}:
        raise CalleeContextError("callee/import context fields differ")
    if any(type(value[key]) is not str or value[key] != expected for key, expected in CONTEXT.items()):
        raise CalleeContextError("callee/import fixed context differs")
    try:
        callee = callees.decode_callees(_canonical(value["callees"]), profile="installed-codec")
        imports = externs.decode_extern_projection(_canonical(value["extern_projection"]), profile="core-alloc-v1")
    except (callees.CalleeError, externs.ExternError):
        raise CalleeContextError("callee/import nested data refused") from None
    if callee.mir.inventory.canonical != imports.inventory.canonical:
        raise CalleeContextError("callee/import local inventories differ")
    crates = {row.index: row.stable_crate_id for row in imports.crates}
    if any(crates.get(row.index) != row.stable_crate_id for row in callee.mir.external_crates):
        raise CalleeContextError("callee/import referenced crate identities differ")
    canonical = _canonical(value)
    if canonical != payload:
        raise CalleeContextError("callee/import encoding is noncanonical")
    return CalleeImportContext(callee, imports, canonical)
