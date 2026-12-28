"""
================================================================
_fake_extension — a stand-in for matrix-rust-python
================================================================

``RustAccel`` needs only an object with
``run_graph_on_cpu(envelope_json) -> str``.  CI does not build the Rust
extension, so the tests inject this one.  It reads the same matrix-ir-json
envelope, evaluates the graph in Python, and rounds every cell to f32 as
``matrix-cpu`` would::

    {"graph": {tensors, inputs, outputs, ops, constants},     {"outputs":
     "inputs": [hex, ...]}                              ──>    [hex, ...]}

It is deliberately strict (dense tensor ids, byte counts, operand and
broadcast ranks, declared output shapes), so that a malformed graph fails
here rather than passing quietly.

**What it does not prove:** that ``matrix-cpu`` reads the envelope the way
this file does.  Only the parity tests, run against the real extension,
check that.
"""

from __future__ import annotations

import json
import math
import struct
from typing import Any


def f32(value: float) -> float:
    """Round a Python float (f64) to the nearest f32."""
    try:
        return struct.unpack("<f", struct.pack("<f", value))[0]
    except OverflowError:
        return math.copysign(math.inf, value)


def _numel(shape: list[int]) -> int:
    return math.prod(shape)  # the empty shape (a scalar) has one cell


_UNARY = {
    "Neg": lambda x: -x,
    "Abs": abs,
    "Tanh": math.tanh,
    "Exp": math.exp,
    "Recip": lambda x: 1.0 / x,
}

_BINARY = {
    "Add": lambda x, y: x + y,
    "Sub": lambda x, y: x - y,
    "Mul": lambda x, y: x * y,
    "Div": lambda x, y: x / y,
    "Max": max,
    "Pow": lambda x, y: x**y,
    "Greater": lambda x, y: 1.0 if x > y else 0.0,
}


def _decode(hex_bytes: str, dtype: str, shape: list[int]) -> list[float]:
    assert dtype == "f32", f"unexpected input dtype {dtype}"
    raw = bytes.fromhex(hex_bytes)
    assert len(raw) == 4 * _numel(shape), f"{len(raw)} bytes for shape {shape}"
    return list(struct.unpack(f"<{_numel(shape)}f", raw))


def _strides(shape: list[int]) -> list[int]:
    return [math.prod(shape[i + 1 :]) for i in range(len(shape))]


def _index(flat: int, shape: list[int]) -> list[int]:
    return [(flat // s) % n for s, n in zip(_strides(shape), shape, strict=True)]


def _reduce(
    kind: str, data: list[float], shape: list[int], axes: list[int], keep: bool
) -> tuple[list[float], list[int]]:
    out_shape = [
        1 if i in axes else n for i, n in enumerate(shape) if keep or i not in axes
    ]
    groups: dict[tuple[int, ...], list[float]] = {}
    for flat, value in enumerate(data):
        index = _index(flat, shape)
        key = tuple(x for i, x in enumerate(index) if i not in axes)
        groups.setdefault(key, []).append(value)
    fold = {
        "ReduceSum": sum,
        "ReduceMean": lambda g: sum(g) / len(g),
        "ReduceMax": max,
    }[kind]
    return [fold(groups[key]) for key in sorted(groups)], out_shape


def _broadcast(data: list[float], shape: list[int], target: list[int]) -> list[float]:
    assert len(shape) == len(target), f"rank mismatch {shape} -> {target}"
    assert all(n in (1, t) for n, t in zip(shape, target, strict=True))
    strides = _strides(shape)
    out = []
    for flat in range(_numel(target)):
        index = _index(flat, target)
        out.append(
            data[
                sum(
                    0 if n == 1 else i * s
                    for i, n, s in zip(index, shape, strides, strict=True)
                )
            ]
        )
    return out


class FakeExtension:
    """Records every envelope it is given, then evaluates it."""

    def __init__(self) -> None:
        self.envelopes: list[dict[str, Any]] = []

    @property
    def op_kinds(self) -> list[str]:
        """Every op run so far, in order."""
        return [op["kind"] for e in self.envelopes for op in e["graph"]["ops"]]

    def run_graph_on_cpu(self, envelope_json: str) -> str:
        envelope = json.loads(envelope_json)
        self.envelopes.append(envelope)
        graph = envelope["graph"]
        # matrix-ir requires ids to be 0, 1, 2, ... in declaration order.
        ids = [t["id"] for t in graph["tensors"]]
        assert ids == list(range(len(ids))), f"tensor ids not dense: {ids}"
        decls = dict(enumerate(graph["tensors"]))

        values: dict[int, list[float]] = {}
        for tid, payload in zip(graph["inputs"], envelope["inputs"], strict=True):
            values[tid] = _decode(payload, decls[tid]["dtype"], decls[tid]["shape"])
        for const in graph["constants"]:
            tid = const["tensor_id"]
            assert const["shape"] == decls[tid]["shape"]
            values[tid] = _decode(const["bytes_hex"], const["dtype"], const["shape"])

        for op in graph["ops"]:
            self._run(op, decls, values)

        outputs = [
            struct.pack(f"<{len(values[t])}f", *values[t]).hex()
            for t in graph["outputs"]
        ]
        return json.dumps({"outputs": outputs})

    def _run(
        self,
        op: dict[str, Any],
        decls: dict[int, dict[str, Any]],
        values: dict[int, list[float]],
    ) -> None:
        kind = op["kind"]
        out = decls[op["output"]]
        shape = out["shape"]

        def operand(name: str) -> tuple[list[float], list[int]]:
            return values[op[name]], decls[op[name]]["shape"]

        if kind == "MatMul":
            (a, (m, k)), (b, (k2, n)) = operand("a"), operand("b")
            assert k == k2 and shape == [m, n]
            result = [
                sum(a[i * k + p] * b[p * n + j] for p in range(k))
                for i in range(m)
                for j in range(n)
            ]
        elif kind in _BINARY:
            (lhs, ls), (rhs, rs) = operand("lhs"), operand("rhs")
            assert ls == rs == shape, f"{kind}: {ls}, {rs} -> {shape}"
            result = [_BINARY[kind](x, y) for x, y in zip(lhs, rhs, strict=True)]
        elif kind in _UNARY:
            data, in_shape = operand("input")
            assert in_shape == shape
            result = [_UNARY[kind](x) for x in data]
        elif kind == "Cast":
            data, in_shape = operand("input")
            assert in_shape == shape and op["dtype"] == out["dtype"]
            result = list(data)
        elif kind == "Broadcast":
            data, in_shape = operand("input")
            assert op["target_shape"] == shape
            result = _broadcast(data, in_shape, shape)
        else:
            data, in_shape = operand("input")
            result, reduced = _reduce(kind, data, in_shape, op["axes"], op["keep_dims"])
            assert reduced == shape, f"{kind}: {reduced} declared {shape}"

        values[op["output"]] = [f32(x) for x in result]
