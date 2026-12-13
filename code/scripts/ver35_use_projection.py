"""Resolve use-prefix data identities, never module or callable effects (VER35bf).

Each imported name can have distinct type/value/macro resolutions. A nested
extern/inventory snapshot scopes its numeric IDs; no IDs are joined across
compiler invocations. Aliases, zero unknown counts and invented packets cannot
authenticate production or authorize any capability. No host service exists.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass

import ver35_definitions as definitions
import ver35_extern_projection as externs
from ver35_json import JSONError, decode_json

MAX_BYTES, MAX_USES, U32 = 512 * 1024, 1024, 2**32 - 1
NAMESPACES = ("type", "value", "macro")
TARGET_KINDS = definitions.KINDS | {"static", "macro", "test_binder_constraints"}
CONTEXT = {key: value for key, value in externs.CONTEXT.items() if key not in {"schema", "scope"}} | {
    "schema": "ver35-resolved-local-uses-v1", "scope": "resolved-local-use-prefixes",
}


class UseProjectionError(Exception):
    """Fixed refusal without producer names, aliases, paths or source values."""


def _canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode("ascii") + b"\n"


def _fields(value, fields):
    if type(value) is not dict or set(value) != set(fields):
        raise UseProjectionError("use projection fields are unsupported")


def _uint(value, maximum=U32):
    if type(value) is not int or not 0 <= value <= maximum:
        raise UseProjectionError("use projection integer is unsupported")
    return value


@dataclass(frozen=True)
class NamespaceResolution:
    namespace: str
    kind: str
    crate: int | None
    definition: int | None
    target_kind: str | None


def _resolution(row, namespace, local, crates):
    _fields(row, ("kind", "crate", "definition", "target_kind"))
    kind = row["kind"]
    if type(kind) is not str or kind not in {"absent", "unknown", "local", "external"}:
        raise UseProjectionError("use projection resolution kind is unsupported")
    if kind in {"absent", "unknown"}:
        if any(row[key] is not None for key in ("crate", "definition", "target_kind")):
            raise UseProjectionError("use projection unresolved target is unsupported")
        return NamespaceResolution(namespace, kind, None, None, None)
    number = _uint(row["crate"])
    index = _uint(row["definition"], len(local) - 1 if kind == "local" else U32)
    target = row["target_kind"]
    if type(target) is not str or target not in TARGET_KINDS:
        raise UseProjectionError("use projection target kind is unsupported")
    if kind == "local":
        if number != 0 or target != local[index].kind:
            raise UseProjectionError("use projection local target differs")
    elif number not in crates:
        raise UseProjectionError("use projection external crate is unknown")
    return NamespaceResolution(namespace, kind, number, index, target)


@dataclass(frozen=True)
class UseBinding:
    definition: int
    kind: str
    alias: str | None
    namespaces: tuple[NamespaceResolution, ...]


def _bindings(rows, projection):
    if type(rows) is not list or len(rows) > MAX_USES:
        raise UseProjectionError("use projection row count exceeds bound")
    local = projection.inventory.definitions
    crates = {crate.index for crate in projection.crates}
    result = []
    for row in rows:
        _fields(row, ("definition", "kind", "alias", "namespaces"))
        index = _uint(row["definition"], len(local) - 1)
        kind, alias = row["kind"], row["alias"]
        if local[index].kind != "use" or type(kind) is not str or kind not in {"single", "glob", "nested"}:
            raise UseProjectionError("use projection local definition or shape is unsupported")
        if kind == "single":
            if type(alias) is not str or len(alias) > 128 or re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", alias) is None:
                raise UseProjectionError("use projection alias is unsupported")
        elif alias is not None:
            raise UseProjectionError("use projection container alias is unsupported")
        _fields(row["namespaces"], NAMESPACES)
        resolutions = tuple(_resolution(row["namespaces"][namespace], namespace, local, crates) for namespace in NAMESPACES)
        if kind != "nested" and all(resolution.kind == "absent" for resolution in resolutions):
            raise UseProjectionError("use projection prefix resolutions are absent")
        if result and result[-1].definition >= index:
            raise UseProjectionError("use projection definitions are not ordered unique")
        result.append(UseBinding(index, kind, alias, resolutions))
    if {row.definition for row in result} != {row.index for row in local if row.kind == "use"}:
        raise UseProjectionError("use projection inventory coverage differs")
    return tuple(result)


@dataclass(frozen=True)
class UseProjection:
    profile: str
    extern_projection: externs.ExternProjection
    uses: tuple[UseBinding, ...]
    canonical: bytes

    def describe(self):
        resolutions = tuple(resolution for row in self.uses for resolution in row.namespaces)
        return {"schema": "ver35-use-projection-diagnostic-v1", "profile": self.profile,
                "identity": {"length": len(self.canonical), "sha256": hashlib.sha256(self.canonical).hexdigest()},
                "use_count": len(self.uses), "single_use_count": sum(row.kind == "single" for row in self.uses),
                "glob_use_count": sum(row.kind == "glob" for row in self.uses),
                "nested_use_count": sum(row.kind == "nested" for row in self.uses),
                "local_namespace_count": sum(row.kind == "local" for row in resolutions),
                "external_namespace_count": sum(row.kind == "external" for row in resolutions),
                "unknown_namespace_count": sum(row.kind == "unknown" for row in resolutions),
                "producer_origin": "not-authenticated", "source_binding": "not-established",
                "dependency_completeness": "not-established", "semantic_completeness": "not-established",
                "use_tree_edges": "not-projected", "target_kind_details": "not-projected",
                "callable_effects": "not-projected", "glob_members": "not-expanded",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_use_projection(payload, *, profile):
    if type(profile) is not str or profile not in {"fixed-fixture", "core-alloc-v1"}:
        raise UseProjectionError("use projection profile is unsupported")
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=16, max_nodes=100000)
    except JSONError:
        raise UseProjectionError("use projection JSON is unsupported") from None
    context = CONTEXT | {"profile": profile, "crate_name": externs.PROFILES[profile][0]}
    _fields(value, context.keys() | {"extern_projection", "uses"})
    if any(type(value[key]) is not str or value[key] != wanted for key, wanted in context.items()):
        raise UseProjectionError("use projection context differs")
    try:
        projection = externs.decode_extern_projection(_canonical(value["extern_projection"]), profile=profile)
    except externs.ExternError:
        raise UseProjectionError("use projection nested extern data is unsupported") from None
    bindings = _bindings(value["uses"], projection)
    canonical = _canonical(value)
    if payload != canonical:
        raise UseProjectionError("use projection bytes are not canonical")
    return UseProjection(profile, projection, bindings, canonical)
