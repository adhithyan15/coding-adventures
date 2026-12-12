"""Decode typed inventory structure, never producer honesty or package effects.

The reusable core takes immutable bytes and a trusted expected profile. Host
input is assembled only by the explicit CLI. Contract: VER35ag.
"""

from __future__ import annotations

import hashlib
import json
from collections import Counter
from dataclasses import dataclass

from ver35_json import JSONError, decode_json

SCHEMA = "ver35-local-definitions-v1"
DESCRIPTION_SCHEMA = "ver35-definition-inventory-diagnostic-v1"
MAX_BYTES = 512 * 1024
MAX_DEPTH = 8
MAX_NODES = 65536
MAX_DEFINITIONS = 4096
PROFILES = {"fixed-fixture": "ver35_definition_fixture", "installed-codec": "wasm_leb128"}
CONTEXT = {"schema": SCHEMA, "scope": "compiler-local-definitions-after-analysis",
           "compiler_commit": "0ef1bc386059596dada8fb65b50425aab2ea637a", "edition": "2021",
           "target": "x86_64-unknown-linux-gnu", "eligibility": "not-evaluated",
           "capability_verdict": "not-evaluated", "semantic_completeness": "not-established"}
SIMPLE_KINDS = frozenset((
    "module", "struct", "union", "enum", "variant", "trait", "type_alias", "foreign_type", "trait_alias",
    "associated_type", "type_parameter", "function", "const", "const_parameter", "associated_function",
    "associated_const", "extern_crate", "use", "foreign_module", "anonymous_const", "opaque_type", "field",
    "lifetime_parameter", "global_asm", "closure", "synthetic_coroutine_body",
))
KINDS = SIMPLE_KINDS | {"constructor", "impl"}


class InventoryError(Exception):
    """Fixed refusal; no raw input, purported proof or path is echoed."""


def _crate(profile):
    if type(profile) is not str or profile not in PROFILES:
        raise InventoryError("expected inventory profile is unsupported")
    return PROFILES[profile]


def _payload(kind, value):
    if type(value) is not dict:
        raise InventoryError("definition payload is unsupported")
    if kind == "constructor":
        if (set(value) != {"owner", "form"} or type(value["owner"]) is not str or type(value["form"]) is not str
                or value["owner"] not in {"struct", "variant"} or value["form"] not in {"function", "constant"}):
            raise InventoryError("constructor payload is unsupported")
    elif kind == "impl":
        if set(value) != {"trait_impl"} or type(value["trait_impl"]) is not bool:
            raise InventoryError("implementation payload is unsupported")
    elif value:
        raise InventoryError("unexpected definition payload fields")
    return tuple(sorted(value.items()))


@dataclass(frozen=True)
class Definition:
    index: int
    kind: str
    parent: int | None
    payload: tuple[tuple[str, str | bool], ...]


@dataclass(frozen=True)
class DefinitionInventory:
    profile: str
    definitions: tuple[Definition, ...]
    canonical: bytes

    def describe(self):
        # Even a fabricated one-node inventory may have valid structure. These
        # fixed states cannot upgrade from parsed producer strings or counts.
        return {"schema": DESCRIPTION_SCHEMA, "profile": self.profile, "scope": "structural-data-only",
                "eligibility": "not-evaluated", "capability_verdict": "not-evaluated",
                "semantic_completeness": "not-established", "source_binding": "not-established",
                "identity": {"sha256": hashlib.sha256(self.canonical).hexdigest(), "length": len(self.canonical)},
                "definition_count": len(self.definitions),
                "kind_counts": dict(sorted(Counter(node.kind for node in self.definitions).items()))}


def decode_inventory(payload, *, profile):
    crate = _crate(profile)
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=MAX_DEPTH, max_nodes=MAX_NODES)
    except JSONError:
        raise InventoryError("definition inventory JSON refused") from None
    if type(value) is not dict or set(value) != set(CONTEXT) | {"crate_name", "definitions"}:
        raise InventoryError("definition inventory fields are unsupported")
    if value["crate_name"] != crate or any(type(value[key]) is not str or value[key] != expected for key, expected in CONTEXT.items()):
        raise InventoryError("definition inventory context or state differs")
    rows = value["definitions"]
    if type(rows) is not list or not 1 <= len(rows) <= MAX_DEFINITIONS:
        raise InventoryError("definition inventory entry count is unsupported")
    result = []
    for index, row in enumerate(rows):
        if type(row) is not dict or set(row) != {"index", "kind", "parent", "payload"}:
            raise InventoryError("definition entry fields are unsupported")
        if type(row["index"]) is not int or row["index"] != index:
            raise InventoryError("definition indices are not contiguous")
        kind, parent = row["kind"], row["parent"]
        if type(kind) is not str or kind not in KINDS:
            raise InventoryError("definition kind is unsupported")
        if index == 0:
            if kind != "module" or parent is not None:
                raise InventoryError("definition root is unsupported")
        elif type(parent) is not int or not 0 <= parent < index:
            raise InventoryError("definition parent graph is unsupported")
        result.append(Definition(index, kind, parent, _payload(kind, row["payload"])))
    encoded = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii") + b"\n"
    if payload != encoded:
        raise InventoryError("definition inventory encoding is noncanonical")
    return DefinitionInventory(profile, tuple(result), encoded)


