"""Bounded resolver module data with explicit missing and ambiguous tables.

One nested use/inventory/crate snapshot scopes numeric IDs. Private visibility,
reexport chains, missing entries and unknowns are partial compiler data, never
grants, precise macro reconstruction or authenticated closure. VER35bi.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from itertools import pairwise

import ver35_use_projection as uses
from ver35_json import JSONError, decode_json

MAX_BYTES, MAX_MODULES, MAX_BINDINGS, MAX_AMBIGUITIES = 512 * 1024, 256, 1024, 128
TYPE_KINDS = frozenset(("module", "struct", "union", "enum", "variant", "trait", "type_alias",
                        "foreign_type", "trait_alias", "associated_type", "type_parameter"))
VALUE_KINDS = frozenset(("function", "const", "const_parameter", "static", "constructor",
                         "associated_function", "associated_const"))
CONTEXT = uses.CONTEXT | {"schema": "ver35-resolver-local-modules-v1", "scope": "local-resolver-module-children"}
TARGET_FIELDS = {"kind", "crate", "definition", "target_kind"}


class ModuleProjectionError(Exception):
    """Fixed refusal without aliases, source, paths or arbitrary producer text."""


def _canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode("ascii") + b"\n"


def _fields(value, fields):
    if type(value) is not dict or set(value) != set(fields):
        raise ModuleProjectionError("module projection fields are unsupported")


def _uint(value):
    if type(value) is not int or not 0 <= value <= uses.U32:
        raise ModuleProjectionError("module projection integer is unsupported")
    return value


def _target(value, namespace, local, crates):
    _fields(value, TARGET_FIELDS)
    try:
        result = uses._resolution(value, namespace, local, crates)
    except uses.UseProjectionError:
        raise ModuleProjectionError("module projection target is unsupported") from None
    if result.kind == "absent":
        raise ModuleProjectionError("module projection child target is absent")
    return result


@dataclass(frozen=True)
class ModuleVisibility:
    kind: str
    module_crate: int | None
    module_definition: int | None


def _visibility(value, local, crates):
    _fields(value, ("kind", "module"))
    if value["kind"] == "public" and value["module"] is None:
        return ModuleVisibility("public", None, None)
    if value["kind"] != "restricted":
        raise ModuleProjectionError("module projection visibility is unsupported")
    reference = value["module"]
    _fields(reference, ("crate", "definition"))
    number, index = _uint(reference["crate"]), _uint(reference["definition"])
    if (number == 0 and (index >= len(local) or local[index].kind != "module")) or (number != 0 and number not in crates):
        raise ModuleProjectionError("module projection visibility reference differs")
    return ModuleVisibility("restricted", number, index)


@dataclass(frozen=True)
class Reexport:
    kind: str
    target: uses.NamespaceResolution | None


def _reexports(rows, local, crates):
    if type(rows) is not list or len(rows) > 16:
        raise ModuleProjectionError("module projection reexport budget exceeded")
    result = []
    for row in rows:
        _fields(row, ("kind", "target"))
        kind = row["kind"]
        if type(kind) is not str or kind not in {"single", "glob", "extern-crate", "macro-use", "macro-export"}:
            raise ModuleProjectionError("module projection reexport kind is unsupported")
        if kind in {"macro-use", "macro-export"}:
            if row["target"] is not None:
                raise ModuleProjectionError("module projection macro reexport identity is unsupported")
            target = None
        else:
            target = _target(row["target"], "unknown", local, crates)
            if target.kind == "unknown" or target.target_kind != ("extern_crate" if kind == "extern-crate" else "use"):
                raise ModuleProjectionError("module projection reexport target differs")
        result.append(Reexport(kind, target))
    return tuple(result)


@dataclass(frozen=True)
class ModuleBinding:
    name: str
    namespace: str
    resolution: uses.NamespaceResolution
    visibility: ModuleVisibility
    reexports: tuple[Reexport, ...]


def _binding(value, local, crates, budget):
    budget[0] += 1
    if budget[0] > MAX_BINDINGS:
        raise ModuleProjectionError("module projection binding budget exceeded")
    _fields(value, ("name", "namespace", "resolution", "visibility", "reexports"))
    name, namespace = value["name"], value["namespace"]
    if type(name) is not str or len(name) > 128 or re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name) is None:
        raise ModuleProjectionError("module projection name is unsupported")
    if type(namespace) is not str or namespace not in {"type", "value", "macro", "unknown"}:
        raise ModuleProjectionError("module projection namespace is unsupported")
    target = _target(value["resolution"], namespace, local, crates)
    if target.kind != "unknown":
        kind = target.target_kind
        expected = "type" if kind in TYPE_KINDS else "value" if kind in VALUE_KINDS else "macro" if kind == "macro" else "unknown"
        if namespace != expected:
            raise ModuleProjectionError("module projection target namespace differs")
    return ModuleBinding(name, namespace, target, _visibility(value["visibility"], local, crates),
                         _reexports(value["reexports"], local, crates))


@dataclass(frozen=True)
class ModuleAmbiguity:
    main: ModuleBinding
    second: ModuleBinding


def _ordered(rows, maximum):
    if type(rows) is not list or len(rows) > maximum:
        raise ModuleProjectionError("module projection array budget exceeded")
    encodings = [_canonical(row) for row in rows]
    if any(first >= second for first, second in pairwise(encodings)):
        raise ModuleProjectionError("module projection array is not ordered unique")
    return rows


@dataclass(frozen=True)
class ModuleRow:
    definition: int
    children_present: bool
    ambiguities_present: bool
    children: tuple[ModuleBinding, ...]
    ambiguities: tuple[ModuleAmbiguity, ...]


def _modules(rows, projection):
    if type(rows) is not list or len(rows) > MAX_MODULES:
        raise ModuleProjectionError("module projection module budget exceeded")
    externs = projection.extern_projection
    local, crates = externs.inventory.definitions, {row.index for row in externs.crates}
    result, budget = [], [0, 0]
    for row in rows:
        _fields(row, ("definition", "children_present", "ambiguities_present", "children", "ambiguities"))
        index = _uint(row["definition"])
        if index >= len(local) or local[index].kind != "module" or (result and index <= result[-1].definition):
            raise ModuleProjectionError("module projection module identity differs")
        for flag, items in (("children_present", "children"), ("ambiguities_present", "ambiguities")):
            if type(row[flag]) is not bool or (not row[flag] and row[items] != []):
                raise ModuleProjectionError("module projection table presence differs")
        children = tuple(_binding(child, local, crates, budget) for child in _ordered(row["children"], MAX_BINDINGS))
        ambiguities = []
        for pair in _ordered(row["ambiguities"], MAX_AMBIGUITIES):
            budget[1] += 1
            if budget[1] > MAX_AMBIGUITIES:
                raise ModuleProjectionError("module projection ambiguity budget exceeded")
            _fields(pair, ("main", "second"))
            if _canonical(pair["main"]) == _canonical(pair["second"]):
                raise ModuleProjectionError("module projection ambiguity identities coincide")
            ambiguities.append(ModuleAmbiguity(_binding(pair["main"], local, crates, budget),
                                               _binding(pair["second"], local, crates, budget)))
        result.append(ModuleRow(index, row["children_present"], row["ambiguities_present"], children, tuple(ambiguities)))
    if {row.definition for row in result} != {row.index for row in local if row.kind == "module"}:
        raise ModuleProjectionError("module projection inventory coverage differs")
    return tuple(result)


@dataclass(frozen=True)
class ModuleProjection:
    profile: str
    use_projection: uses.UseProjection
    modules: tuple[ModuleRow, ...]
    canonical: bytes

    def describe(self):
        bindings = tuple(binding for row in self.modules for binding in (
            *row.children, *(binding for pair in row.ambiguities for binding in (pair.main, pair.second))))
        return {"schema": "ver35-module-projection-diagnostic-v1", "profile": self.profile,
                "identity": {"length": len(self.canonical), "sha256": hashlib.sha256(self.canonical).hexdigest()},
                "module_count": len(self.modules), "binding_count": len(bindings),
                "ambiguity_count": sum(len(row.ambiguities) for row in self.modules),
                "unknown_resolution_count": sum(row.resolution.kind == "unknown" for row in bindings),
                "unknown_namespace_count": sum(row.namespace == "unknown" for row in bindings),
                "nested_use_unknown_namespace_count": self.use_projection.describe()["unknown_namespace_count"],
                "reexport_count": sum(len(row.reexports) for row in bindings),
                "missing_children_table_count": sum(not row.children_present for row in self.modules),
                "missing_ambiguity_table_count": sum(not row.ambiguities_present for row in self.modules),
                "producer_origin": "not-authenticated", "table_coverage": "data-only",
                "source_binding": "not-established", "dependency_completeness": "not-established",
                "semantic_completeness": "not-established", "identifier_hygiene": "not-projected",
                "glob_members": "not-projected", "stripped_cfg": "not-projected", "callable_effects": "not-projected",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_module_projection(payload, *, profile):
    if type(profile) is not str or profile not in {"fixed-fixture", "core-alloc-v1"}:
        raise ModuleProjectionError("module projection profile is unsupported")
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=16, max_nodes=100000)
    except JSONError:
        raise ModuleProjectionError("module projection JSON is unsupported") from None
    context = CONTEXT | {"profile": profile, "crate_name": uses.externs.PROFILES[profile][0]}
    _fields(value, context.keys() | {"use_projection", "modules"})
    if any(type(value[key]) is not str or value[key] != wanted for key, wanted in context.items()):
        raise ModuleProjectionError("module projection context differs")
    try:
        projection = uses.decode_use_projection(_canonical(value["use_projection"]), profile=profile)
    except uses.UseProjectionError:
        raise ModuleProjectionError("module projection nested use data is unsupported") from None
    rows = _modules(value["modules"], projection)
    canonical = _canonical(value)
    if payload != canonical:
        raise ModuleProjectionError("module projection bytes are not canonical")
    return ModuleProjection(profile, projection, rows, canonical)
