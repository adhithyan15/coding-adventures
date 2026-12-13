"""Ordered MIR categories expose operations, never their complete effects.

The unchanged combined receiver first admits one internally consistent context.
Its MIR counts then constrain every statement row: omission is a refusal, not
an empty effect set. Tags retain no type/place/operand semantics. This pure
bytes boundary acquires no host service or publication authority. VER35cr.
"""

from __future__ import annotations

import hashlib
import json
from dataclasses import dataclass

import ver35_callee_import_context as context
from ver35_json import JSONError, decode_json

CONTEXT = {"schema": "ver35-mir-statement-categories-v1", "scope": "local-function-and-associated-function-statement-categories",
           "profile": "core-alloc-v1", "context_relation": "single-compiler-context-data",
           "capability_verdict": "not-evaluated", "eligibility": "not-evaluated", "semantic_completeness": "not-established"}
KINDS = frozenset(("assign", "fake-read", "set-discriminant", "storage-live", "storage-dead", "place-mention", "ascribe-user-type",
                   "coverage", "intrinsic", "const-eval-counter", "nop", "backward-incompatible-drop-hint"))
RVALUES = frozenset(("use", "repeat", "ref", "thread-local-ref", "raw-ptr", "cast", "binary-op", "unary-op", "discriminant",
                     "aggregate", "copy-for-deref", "wrap-unsafe-binder", "reborrow"))
INTRINSICS = frozenset(("assume", "copy-non-overlapping"))
STORAGE = frozenset(("storage-live", "storage-dead"))
MAX_BYTES, MAX_DEPTH, MAX_NODES = 512*1024, 20, 100000
MAX_LOCALS, MAX_STATEMENTS, MAX_TOTAL_LOCALS = 4096, 65536, 65536


class StatementError(Exception):
    """Fixed refusal without caller symbols, source, private paths or authority."""


def _canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii")+b"\n"


def _fields(value, fields):
    if type(value) is not dict or set(value) != set(fields):
        raise StatementError("MIR statement fields differ")


def _integer(value, maximum):
    if type(value) is not int or not 0 <= value <= maximum:
        raise StatementError("MIR statement integer exceeds bounds")
    return value


@dataclass(frozen=True)
class Statement:
    index: int
    kind: str
    rvalue: str | None
    intrinsic: str | None
    local: int | None


@dataclass(frozen=True)
class StatementBlock:
    index: int
    statements: tuple[Statement, ...]


@dataclass(frozen=True)
class StatementBody:
    owner: int
    local_count: int
    blocks: tuple[StatementBlock, ...]


@dataclass(frozen=True)
class StatementProjection:
    context: context.CalleeImportContext
    bodies: tuple[StatementBody, ...]
    canonical: bytes

    def describe(self):
        blocks = tuple(block for body in self.bodies for block in body.blocks)
        rows = tuple(row for block in blocks for row in block.statements)
        return {"schema": "ver35-mir-statement-categories-diagnostic-v1", "scope": "ordered-statement-category-data-only",
                "identity": {"length": len(self.canonical), "sha256": hashlib.sha256(self.canonical).hexdigest()},
                "context": self.context.describe(), "body_count": len(self.bodies), "block_count": len(blocks),
                "statement_count": len(rows), "local_declaration_count": sum(body.local_count for body in self.bodies),
                "statement_categories": {kind: sum(row.kind == kind for row in rows) for kind in sorted(KINDS)},
                "rvalue_categories": {kind: sum(row.rvalue == kind for row in rows) for kind in sorted(RVALUES)},
                "intrinsic_categories": {kind: sum(row.intrinsic == kind for row in rows) for kind in sorted(INTRINSICS)},
                "type_details": "not-projected", "place_details": "not-projected", "operand_details": "not-projected",
                "statement_effects": "not-analyzed", "instance_resolution": "not-resolved", "effect_closure": "not-established",
                "same_execution": "not-established", "producer_origin": "not-authenticated", "source_binding": "not-established",
                "metadata_binding": "not-established", "semantic_completeness": "not-established",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def _statement(value, index, local_count):
    _fields(value, ("index", "kind", "rvalue", "intrinsic", "local"))
    if _integer(value["index"], MAX_STATEMENTS-1) != index:
        raise StatementError("MIR statement indices are not contiguous")
    kind, rvalue, intrinsic, local = (value[key] for key in ("kind", "rvalue", "intrinsic", "local"))
    if type(kind) is not str or kind not in KINDS:
        raise StatementError("MIR statement kind is unsupported")
    if kind == "assign":
        if type(rvalue) is not str or rvalue not in RVALUES:
            raise StatementError("MIR statement rvalue is unsupported")
    elif rvalue is not None:
        raise StatementError("MIR nonassignment contains a rvalue")
    if kind == "intrinsic":
        if type(intrinsic) is not str or intrinsic not in INTRINSICS:
            raise StatementError("MIR statement intrinsic is unsupported")
    elif intrinsic is not None:
        raise StatementError("MIR nonintrinsic contains intrinsic data")
    if kind in STORAGE:
        local = _integer(local, local_count-1)
    elif local is not None:
        raise StatementError("MIR nonstorage contains storage local data")
    return Statement(index, kind, rvalue, intrinsic, local)


def _bodies(value, snapshot):
    if type(value) is not list or len(value) != len(snapshot.bodies):
        raise StatementError("MIR statement body coverage differs")
    bodies, total_locals, total_statements = [], 0, 0
    for record, expected in zip(value, snapshot.bodies, strict=True):
        _fields(record, ("owner", "local_count", "blocks"))
        if _integer(record["owner"], 2**32-1) != expected.owner:
            raise StatementError("MIR statement body order or owner differs")
        count = _integer(record["local_count"], MAX_LOCALS)
        total_locals += count
        if count == 0 or total_locals > MAX_TOTAL_LOCALS:
            raise StatementError("MIR statement local declarations exceed bounds")
        raw_blocks = record["blocks"]
        if type(raw_blocks) is not list or len(raw_blocks) != len(expected.blocks):
            raise StatementError("MIR statement block coverage differs")
        blocks = []
        for raw, block in zip(raw_blocks, expected.blocks, strict=True):
            _fields(raw, ("index", "statements"))
            if _integer(raw["index"], len(expected.blocks)-1) != block.index:
                raise StatementError("MIR statement block order differs")
            rows = raw["statements"]
            if type(rows) is not list or len(rows) != block.statement_count:
                raise StatementError("MIR statement row coverage differs")
            total_statements += len(rows)
            if total_statements > MAX_STATEMENTS:
                raise StatementError("MIR statement aggregate exceeds bounds")
            blocks.append(StatementBlock(block.index, tuple(_statement(row, index, count) for index, row in enumerate(rows))))
        bodies.append(StatementBody(expected.owner, count, tuple(blocks)))
    return tuple(bodies)


def decode_statements(payload):
    try:
        value = decode_json(payload, max_bytes=MAX_BYTES, max_depth=MAX_DEPTH, max_nodes=MAX_NODES)
    except JSONError:
        raise StatementError("MIR statement JSON refused") from None
    _fields(value, CONTEXT.keys() | {"context", "bodies"})
    if any(type(value[key]) is not str or value[key] != expected for key, expected in CONTEXT.items()):
        raise StatementError("MIR statement fixed context differs")
    try:
        nested = context.decode_context(_canonical(value["context"]))
    except context.CalleeContextError:
        raise StatementError("MIR statement nested context refused") from None
    bodies = _bodies(value["bodies"], nested.callees.mir)
    canonical = _canonical(value)
    if payload != canonical:
        raise StatementError("MIR statement encoding is noncanonical")
    return StatementProjection(nested, bodies, canonical)
