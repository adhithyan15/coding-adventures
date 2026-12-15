"""Decode partial typed MIR structure, never dispatch, effects or authority.

Pure byte/profile core. Compiler-local indices and stable crate hashes remain
unauthenticated claims. No host service, CLI or backend is acquired. VER35aj.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from itertools import pairwise

import ver35_definitions as definitions
from ver35_json import JSONError, decode_json

SCHEMA = "ver35-function-mir-projection-v1"
CONTEXT = {key: value for key, value in definitions.CONTEXT.items() if key not in {"schema", "scope"}} | {
    "schema": SCHEMA, "scope": "local-function-and-associated-function-terminators",
    "mir_phase": "optimized-mir", "optimization": "opt-level-0", "panic": "abort",
}
MAX_BYTES, MAX_DEPTH, MAX_NODES = 512 * 1024, 12, 100000
MAX_BLOCKS, MAX_STATEMENTS, MAX_EXTERNAL_CRATES = 2048, 65536, 1024
U32 = 2**32 - 1
FUNCTIONS = frozenset(("function", "associated_function"))
TERMINATORS = {"goto": (1, 1), "switch-int": (1, 256), "unwind-resume": (0, 0), "unwind-terminate": (0, 0),
               "return": (0, 0), "unreachable": (0, 0), "drop": (1, 3), "call": (0, 2), "tail-call": (0, 0), "assert": (1, 2)}


class ProjectionError(Exception):
    """Fixed structural refusal without raw producer data or purported proof."""


def _fields(value, keys):
    if type(value) is not dict or set(value) != set(keys):
        raise ProjectionError("typed MIR fields are unsupported")


def _integer(value, maximum):
    if type(value) is not int or not 0 <= value <= maximum:
        raise ProjectionError("typed MIR integer is unsupported")
    return value


def _indices(value, count):
    if type(value) is not list or len(value) > count:
        raise ProjectionError("typed MIR index array is unsupported")
    result = tuple(_integer(index, count - 1) for index in value)
    if any(left >= right for left, right in pairwise(result)):
        raise ProjectionError("typed MIR indices are not ordered unique")
    return result


@dataclass(frozen=True)
class Callee:
    kind: str
    crate: int | None = None
    index: int | None = None


@dataclass(frozen=True)
class Block:
    index: int
    statement_count: int
    terminator: str
    successors: tuple[int, ...]
    callee: Callee | None


@dataclass(frozen=True)
class Body:
    owner: int
    blocks: tuple[Block, ...]


@dataclass(frozen=True)
class ExternalCrate:
    index: int
    stable_crate_id: str


@dataclass(frozen=True)
class Projection:
    profile: str
    inventory: definitions.DefinitionInventory
    external_crates: tuple[ExternalCrate, ...]
    bodies: tuple[Body, ...]
    unavailable_functions: tuple[int, ...]
    unprojected_mir_keys: tuple[int, ...]
    canonical: bytes

    def describe(self):
        # Even an invented, internally consistent record has only structure.
        # Do not derive semantic/authorization states from absence of rows.
        blocks = tuple(block for body in self.bodies for block in body.blocks)
        return {"schema": "ver35-mir-projection-diagnostic-v1", "scope": "structural-data-only", "profile": self.profile,
                "identity": {"sha256": hashlib.sha256(self.canonical).hexdigest(), "length": len(self.canonical)},
                "body_count": len(self.bodies), "block_count": len(blocks), "external_crate_count": len(self.external_crates),
                "unavailable_function_count": len(self.unavailable_functions), "unprojected_mir_key_count": len(self.unprojected_mir_keys),
                "unresolved_function_pointers": sum(block.callee is not None and block.callee.kind == "function-pointer" for block in blocks),
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated", "semantic_completeness": "not-established",
                "source_binding": "not-established", "producer_origin": "not-authenticated"}


def _callee(value, nodes):
    if type(value) is not dict:
        raise ProjectionError("typed MIR callee is unsupported")
    if value.get("kind") == "function-pointer":
        _fields(value, ("kind", "instance"))
        if value["instance"] != "not-resolved":
            raise ProjectionError("typed MIR callee resolution claim is unsupported")
        return Callee("function-pointer")
    if value.get("kind") != "definition":
        raise ProjectionError("typed MIR callee kind is unsupported")
    _fields(value, ("kind", "crate", "index", "generic_arguments", "instance"))
    if value["generic_arguments"] != "not-projected" or value["instance"] != "not-resolved":
        raise ProjectionError("typed MIR callee resolution claim is unsupported")
    crate, index = _integer(value["crate"], U32), _integer(value["index"], U32)
    if crate == 0:
        if index >= len(nodes):
            raise ProjectionError("typed MIR local callee is unavailable")
        node = nodes[index]
        if node.kind not in FUNCTIONS and not (node.kind == "constructor" and dict(node.payload)["form"] == "function"):
            raise ProjectionError("typed MIR local callee is not callable")
    return Callee("definition", crate, index)


def _blocks(value, nodes):
    if type(value) is not list or not 1 <= len(value) <= MAX_BLOCKS:
        raise ProjectionError("typed MIR block count is unsupported")
    result = []
    for index, block in enumerate(value):
        _fields(block, ("index", "statement_count", "terminator", "successors", "callee"))
        if _integer(block["index"], MAX_BLOCKS - 1) != index:
            raise ProjectionError("typed MIR blocks are not contiguous")
        count = _integer(block["statement_count"], MAX_STATEMENTS)
        kind, targets = block["terminator"], block["successors"]
        if type(kind) is not str or kind not in TERMINATORS:
            raise ProjectionError("typed MIR terminator is unsupported")
        low, high = TERMINATORS[kind]
        if type(targets) is not list or not low <= len(targets) <= high:
            raise ProjectionError("typed MIR successor count is unsupported")
        successors = tuple(_integer(target, len(value) - 1) for target in targets)
        callee = _callee(block["callee"], nodes) if kind in {"call", "tail-call"} else None
        if callee is None and block["callee"] is not None:
            raise ProjectionError("typed MIR noncall contains a callee")
        result.append(Block(index, count, kind, successors, callee))
    return tuple(result)


def _external_crates(value, referenced):
    if type(value) is not list or len(value) > MAX_EXTERNAL_CRATES:
        raise ProjectionError("typed MIR external crate count is unsupported")
    result, previous = [], 0
    for row in value:
        _fields(row, ("index", "stable_crate_id"))
        index, stable = _integer(row["index"], U32), row["stable_crate_id"]
        if index <= previous or type(stable) is not str or not re.fullmatch(r"[0-9a-f]{16}", stable):
            raise ProjectionError("typed MIR external crate identity is unsupported")
        result.append(ExternalCrate(index, stable))
        previous = index
    if referenced != {row.index for row in result}:
        raise ProjectionError("typed MIR external crate references differ")
    return tuple(result)


def decode_projection(payload, *, profile):
    if type(profile) is not str or profile not in definitions.PROFILES:
        raise ProjectionError("expected typed MIR profile is unsupported")
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=MAX_DEPTH, max_nodes=MAX_NODES)
    except JSONError:
        raise ProjectionError("typed MIR JSON refused") from None
    _fields(value, set(CONTEXT) | {"crate_name", "inventory", "external_crates", "bodies", "unavailable_functions", "unprojected_mir_keys"})
    if any(type(value[key]) is not str or value[key] != expected for key, expected in CONTEXT.items()):
        raise ProjectionError("typed MIR context or state differs")
    try:
        inventory_bytes = json.dumps(value["inventory"], sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode("ascii") + b"\n"
        inventory = definitions.decode_inventory(inventory_bytes, profile=profile)
    except definitions.InventoryError:
        raise ProjectionError("typed MIR nested inventory refused") from None
    if value["crate_name"] != definitions.PROFILES[profile]:
        raise ProjectionError("typed MIR crate context differs")
    nodes = inventory.definitions
    unavailable = _indices(value["unavailable_functions"], len(nodes))
    unprojected = _indices(value["unprojected_mir_keys"], len(nodes))
    if type(value["bodies"]) is not list or len(value["bodies"]) > len(nodes):
        raise ProjectionError("typed MIR body array is unsupported")
    bodies, owners, blocks, statements, referenced = [], [], 0, 0, set()
    for body in value["bodies"]:
        _fields(body, ("owner", "blocks"))
        owner = _integer(body["owner"], len(nodes) - 1)
        if nodes[owner].kind not in FUNCTIONS or owners and owners[-1] >= owner:
            raise ProjectionError("typed MIR owners are not ordered functions")
        selected = _blocks(body["blocks"], nodes)
        blocks += len(selected)
        statements += sum(block.statement_count for block in selected)
        if blocks > MAX_BLOCKS or statements > MAX_STATEMENTS:
            raise ProjectionError("typed MIR aggregate budget exceeded")
        referenced.update(block.callee.crate for block in selected if block.callee is not None and block.callee.crate not in (0, None))
        bodies.append(Body(owner, selected))
        owners.append(owner)
    functions = {node.index for node in nodes if node.kind in FUNCTIONS}
    if set(owners) & set(unavailable) or set(owners) | set(unavailable) != functions or set(unprojected) & functions:
        raise ProjectionError("typed MIR function coverage differs")
    external = _external_crates(value["external_crates"], referenced)
    canonical = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode("ascii") + b"\n"
    if payload != canonical:
        raise ProjectionError("typed MIR encoding is noncanonical")
    return Projection(profile, inventory, external, tuple(bodies), unavailable, unprojected, canonical)
