"""Decode resolved extern identities, never crate effects or producer honesty.

Pure data only. Aliases/indices/stable crate IDs are not authenticated source
or dependency closure. No host service, CLI or policy grant exists. VER35at.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from itertools import pairwise

import ver35_definitions as definitions
from ver35_json import JSONError, decode_json

MAX_BYTES, MAX_DEPTH, MAX_NODES = 512 * 1024, 12, 100000
MAX_CRATES, MAX_BINDINGS, U32 = 1024, 4096, 2**32 - 1
PROFILES = {"fixed-fixture": ("ver35_definition_fixture", "fixed-fixture"),
            "core-alloc-v1": ("wasm_leb128", "installed-codec")}
CONTEXT = {key: value for key, value in definitions.CONTEXT.items() if key not in {"schema", "scope"}} | {
    "schema": "ver35-resolved-extern-crates-v1", "scope": "resolved-local-extern-crate-declarations",
    "snapshot": "after-analysis", "optimization": "opt-level-0", "panic": "abort",
}


class ExternError(Exception):
    """Fixed refusal without producer aliases, source or caller values."""


def _canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii") + b"\n"


def _fields(value, keys):
    if type(value) is not dict or set(value) != set(keys):
        raise ExternError("extern projection fields are unsupported")


def _integer(value, maximum):
    if type(value) is not int or not 0 <= value <= maximum:
        raise ExternError("extern projection integer is unsupported")
    return value


def _name(value):
    if type(value) is not str or len(value) > 128 or re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]{0,127}", value) is None:
        raise ExternError("extern projection name is unsupported")
    return value


@dataclass(frozen=True)
class ResolvedCrate:
    index: int
    name: str
    stable_crate_id: str


@dataclass(frozen=True)
class ExternBinding:
    definition: int
    kind: str
    declared_name: str
    alias: str
    crate: int | None


@dataclass(frozen=True)
class ExternProjection:
    profile: str
    inventory: definitions.DefinitionInventory
    crates: tuple[ResolvedCrate, ...]
    bindings: tuple[ExternBinding, ...]
    canonical: bytes

    def describe(self):
        bound = {row.crate for row in self.bindings if row.kind == "external"}
        std = {row.index for row in self.crates if row.name == "std"}
        # A known name's absence in invented data establishes no capability
        # property. Unknown imports and loaded-but-unbound crates stay visible.
        return {"schema": "ver35-extern-projection-diagnostic-v1", "profile": self.profile,
                "identity": {"sha256": hashlib.sha256(self.canonical).hexdigest(), "length": len(self.canonical)},
                "declaration_count": len(self.bindings), "external_crate_count": len(self.crates),
                "unbound_external_crate_count": sum(row.index not in bound for row in self.crates),
                "unresolved_import_count": sum(row.kind == "unresolved" for row in self.bindings),
                "local_self_count": sum(row.kind == "local-self" for row in self.bindings),
                "unprojected_use_count": sum(row.kind == "use" for row in self.inventory.definitions),
                "loaded_std_crate_count": len(std),
                "resolved_std_binding_count": sum(row.kind == "external" and row.crate in std for row in self.bindings),
                "source_binding": "not-established", "semantic_completeness": "not-established",
                "dependency_completeness": "not-established", "producer_origin": "not-authenticated",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def _crates(rows):
    if type(rows) is not list or len(rows) > MAX_CRATES:
        raise ExternError("extern projection crate table exceeds bounds")
    result, identities = [], set()
    for row in rows:
        _fields(row, ("index", "name", "stable_crate_id"))
        index = _integer(row["index"], U32)
        stable = row["stable_crate_id"]
        if (index == 0 or type(stable) is not str or re.fullmatch(r"[0-9a-f]{16}", stable) is None
                or stable in identities):
            raise ExternError("extern projection crate identity is unsupported")
        identities.add(stable)
        result.append(ResolvedCrate(index, _name(row["name"]), stable))
    if any(left.index >= right.index for left, right in pairwise(result)):
        raise ExternError("extern projection crate indices are not ordered unique")
    return tuple(result)


def _bindings(rows, inventory, crates):
    if type(rows) is not list or len(rows) > MAX_BINDINGS:
        raise ExternError("extern projection binding count exceeds bounds")
    result = []
    for row in rows:
        _fields(row, ("definition", "kind", "declared_name", "alias", "crate"))
        index = _integer(row["definition"], len(inventory.definitions) - 1)
        if inventory.definitions[index].kind != "extern_crate":
            raise ExternError("extern projection references a non-extern definition")
        kind, number = row["kind"], row["crate"]
        declared, alias = _name(row["declared_name"]), _name(row["alias"])
        if type(kind) is not str or kind not in {"external", "local-self", "unresolved"}:
            raise ExternError("extern projection binding kind is unsupported")
        if kind == "local-self":
            if declared != "self" or type(number) is not int or number != 0:
                raise ExternError("extern projection self binding is unsupported")
        else:
            if declared == "self":
                raise ExternError("extern projection self declaration differs")
            if kind == "external":
                number = _integer(number, U32)
                if number not in crates:
                    raise ExternError("extern projection crate reference is unknown")
            elif number is not None:
                raise ExternError("extern projection unresolved binding differs")
        result.append(ExternBinding(index, kind, declared, alias, number))
    required = {row.index for row in inventory.definitions if row.kind == "extern_crate"}
    if (any(left.definition >= right.definition for left, right in pairwise(result))
            or {row.definition for row in result} != required):
        raise ExternError("extern projection declaration coverage differs")
    return tuple(result)


def decode_extern_projection(payload, *, profile):
    if type(profile) is not str or profile not in PROFILES:
        raise ExternError("extern projection profile is unsupported")
    crate, inventory_profile = PROFILES[profile]
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=MAX_DEPTH, max_nodes=MAX_NODES)
    except JSONError:
        raise ExternError("extern projection JSON is unsupported") from None
    context = CONTEXT | {"profile": profile, "crate_name": crate}
    _fields(value, context.keys() | {"inventory", "external_crates", "bindings"})
    if any(type(value[key]) is not str or value[key] != expected for key, expected in context.items()):
        raise ExternError("extern projection context differs")
    try:
        inventory = definitions.decode_inventory(_canonical(value["inventory"]), profile=inventory_profile)
    except definitions.InventoryError:
        raise ExternError("extern projection inventory is unsupported") from None
    crates = _crates(value["external_crates"])
    bindings = _bindings(value["bindings"], inventory, {row.index for row in crates})
    canonical = _canonical(value)
    if payload != canonical:
        raise ExternError("extern projection encoding is noncanonical")
    return ExternProjection(profile, inventory, crates, bindings, canonical)
