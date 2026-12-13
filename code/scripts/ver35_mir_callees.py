"""Bind projected nonlocal FnDef pairs to structural hashes, never effects.

MIR already records calls. This separate data profile accounts for each
distinct external definition referenced there, without paths/name allowlists,
generic instance resolution or a metadata/source authority claim. Compiler
hashes are structural labels, not cryptographic provenance. VER35ci.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from itertools import pairwise

import ver35_definitions as definitions
import ver35_mir_projection as mir
from ver35_json import JSONError, decode_json

CONTEXT = mir.CONTEXT | {"schema": "ver35-mir-external-definitions-v1", "scope": "projected-nonlocal-fndef-identities"}
MAX_BYTES, MAX_DEPTH, MAX_NODES, MAX_DEFINITIONS = 512*1024, 16, 100000, 2048
U32 = 2**32-1
KINDS = frozenset(("function", "associated_function", "function_constructor"))


class CalleeError(Exception):
    """Fixed refusal without caller data, symbols, source or private paths."""


def _canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii")+b"\n"


def _fields(value, keys):
    if type(value) is not dict or set(value) != set(keys):
        raise CalleeError("MIR external definition fields differ")


def _integer(value):
    if type(value) is not int or not 0 <= value <= U32:
        raise CalleeError("MIR external definition index differs")
    return value


def _hash(value):
    if type(value) is not str or re.fullmatch(r"[0-9a-f]{16}", value) is None:
        raise CalleeError("MIR external definition hash differs")
    return value


def _references(snapshot):
    return tuple((block.callee.crate, block.callee.index) for body in snapshot.bodies for block in body.blocks
                 if block.callee is not None and block.callee.kind == "definition" and block.callee.crate != 0)


@dataclass(frozen=True)
class ExternalDefinition:
    crate: int
    index: int
    definition_kind: str
    stable_crate_id: str
    local_path_hash: str


@dataclass(frozen=True)
class CalleeProjection:
    profile: str
    mir: mir.Projection
    definitions: tuple[ExternalDefinition, ...]
    canonical: bytes

    def describe(self):
        nested = self.mir.describe()
        return {"schema": "ver35-mir-callees-diagnostic-v1", "scope": "external-definition-identities-only", "profile": self.profile,
                "identity": {"length": len(self.canonical), "sha256": hashlib.sha256(self.canonical).hexdigest()},
                "external_definition_count": len(self.definitions), "referenced_external_call_count": len(_references(self.mir)),
                "unresolved_function_pointers": nested["unresolved_function_pointers"],
                "unavailable_function_count": nested["unavailable_function_count"], "unprojected_mir_key_count": nested["unprojected_mir_key_count"],
                "generic_arguments": "not-projected", "instance_resolution": "not-resolved", "statement_effects": "not-analyzed",
                "metadata_binding": "not-established", "source_binding": "not-established", "producer_origin": "not-authenticated",
                "semantic_completeness": "not-established", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def _definitions(value, snapshot):
    if type(value) is not list or len(value) > MAX_DEFINITIONS:
        raise CalleeError("MIR external definition table exceeds bounds")
    crates = {row.index: row.stable_crate_id for row in snapshot.external_crates}
    if len(set(crates.values())) != len(crates):
        raise CalleeError("MIR external crate structural identities collide")
    result, hashes = [], set()
    for row in value:
        _fields(row, ("crate", "index", "definition_kind", "stable_crate_id", "local_path_hash"))
        crate, index = _integer(row["crate"]), _integer(row["index"])
        stable, local = _hash(row["stable_crate_id"]), _hash(row["local_path_hash"])
        kind = row["definition_kind"]
        if type(kind) is not str or kind not in KINDS:
            raise CalleeError("MIR external definition kind differs")
        if crate == 0 or crates.get(crate) != stable or (crate, local) in hashes:
            raise CalleeError("MIR external definition identity differs")
        hashes.add((crate, local))
        result.append(ExternalDefinition(crate, index, kind, stable, local))
    pairs = tuple((row.crate, row.index) for row in result)
    if any(left >= right for left, right in pairwise(pairs)) or set(pairs) != set(_references(snapshot)):
        raise CalleeError("MIR external definition coverage or order differs")
    return tuple(result)


def decode_callees(payload, *, profile):
    if type(profile) is not str or profile not in definitions.PROFILES:
        raise CalleeError("MIR external definition profile differs")
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=MAX_DEPTH, max_nodes=MAX_NODES)
    except JSONError:
        raise CalleeError("MIR external definition JSON refused") from None
    _fields(value, CONTEXT.keys() | {"crate_name", "mir", "definitions"})
    expected = CONTEXT | {"crate_name": definitions.PROFILES[profile]}
    if any(type(value[key]) is not str or value[key] != item for key, item in expected.items()):
        raise CalleeError("MIR external definition context differs")
    try:
        snapshot = mir.decode_projection(_canonical(value["mir"]), profile=profile)
    except mir.ProjectionError:
        raise CalleeError("MIR external nested projection refused") from None
    rows = _definitions(value["definitions"], snapshot)
    canonical = _canonical(value)
    if payload != canonical:
        raise CalleeError("MIR external definition encoding is noncanonical")
    return CalleeProjection(profile, snapshot, rows, canonical)
