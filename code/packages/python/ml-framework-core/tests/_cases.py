"""
================================================================
_cases — every accelerated op, run with a chosen accelerator
================================================================

Both the dispatch tests (fake extension, tiny tensors) and the parity tests
(real extension, production-sized tensors) ask the same question: *does this
op give the same numbers with accelerator X as in pure Python?*  A case is
the op written once, taking the accelerator and the tensor size as arguments::

    CASES["relu"](accel, rows, cols) -> [output, input grads ...]

Forward and backward both run, so each case also checks that the backward
pass follows the accelerator the forward pass was given.
"""

from __future__ import annotations

import random
from collections.abc import Callable
from typing import Any

from ml_framework_core import (
    AbsFunction,
    AddFunction,
    DivFunction,
    Function,
    GELUFunction,
    MatMulFunction,
    MeanFunction,
    MulFunction,
    NegFunction,
    PowFunction,
    ReLUFunction,
    RustAccel,
    SigmoidFunction,
    SoftmaxFunction,
    SubFunction,
    SumFunction,
    TanhFunction,
    Tensor,
)

Case = Callable[[RustAccel, int, int], list[list[float]]]


def _tensor(shape: tuple[int, ...], seed: int, low: float, high: float) -> Tensor:
    """A reproducible tensor that asks for a gradient."""
    rng = random.Random(seed)
    size = 1
    for n in shape:
        size *= n
    data = [rng.uniform(low, high) for _ in range(size)]
    return Tensor(data, shape, requires_grad=True)


def _run(
    accel: RustAccel, fn: type[Function], inputs: list[Tensor], *args: Any
) -> list[list[float]]:
    """Forward then backward; return the output and every input gradient.

    The seed gradient varies from cell to cell so that a transposed or
    misaligned gradient cannot pass by symmetry.
    """
    out = fn.apply(*inputs, *args, accel=accel)
    seed = [float(i % 7 - 3) for i in range(out.numel)]
    out.backward(Tensor(seed, out.shape))
    return [out.data] + [t.grad.data for t in inputs]


def _unary(fn: type[Function], *args: Any) -> Case:
    def case(accel: RustAccel, rows: int, cols: int) -> list[list[float]]:
        return _run(accel, fn, [_tensor((rows, cols), 1, -3.0, 3.0)], *args)

    return case


def _binary(fn: type[Function]) -> Case:
    def case(accel: RustAccel, rows: int, cols: int) -> list[list[float]]:
        a = _tensor((rows, cols), 2, -1.0, 1.0)
        b = _tensor((rows, cols), 3, 0.5, 1.5)  # away from zero, for Div
        return _run(accel, fn, [a, b])

    return case


def _pow(accel: RustAccel, rows: int, cols: int) -> list[list[float]]:
    a = _tensor((rows, cols), 4, 0.1, 2.0)  # positive: 2.5 is not an integer
    return _run(accel, PowFunction, [a], 2.5)


def _matmul(accel: RustAccel, rows: int, cols: int) -> list[list[float]]:
    inner = min(rows, cols, 48)
    a = _tensor((min(rows, 32), inner), 5, -1.0, 1.0)
    b = _tensor((inner, min(cols, 24)), 6, -1.0, 1.0)
    return _run(accel, MatMulFunction, [a, b])


CASES: dict[str, Case] = {
    "add": _binary(AddFunction),
    "sub": _binary(SubFunction),
    "mul": _binary(MulFunction),
    "div": _binary(DivFunction),
    "neg": _unary(NegFunction),
    "abs": _unary(AbsFunction),
    "pow": _pow,
    "matmul": _matmul,
    "relu": _unary(ReLUFunction),
    "sigmoid": _unary(SigmoidFunction),
    "tanh": _unary(TanhFunction),
    "gelu": _unary(GELUFunction),
    "softmax_dim0": _unary(SoftmaxFunction, 0),
    "softmax_dim1": _unary(SoftmaxFunction, 1),
    "sum_all": _unary(SumFunction, None, False),
    "sum_dim0": _unary(SumFunction, 0, False),
    "sum_dim1_keep": _unary(SumFunction, 1, True),
    "mean_all": _unary(MeanFunction, None, False),
    "mean_dim0": _unary(MeanFunction, 0, False),
    "mean_dim1_keep": _unary(MeanFunction, -1, True),
}


def assert_close(
    actual: list[list[float]],
    expected: list[list[float]],
    rtol: float = 1e-3,
    atol: float = 1e-4,
) -> None:
    """Compare two case results within the f32-versus-f64 budget.

    Rust computes in f32 and Python in f64.  Near zero the *relative* error
    of that rounding explodes, so the denominator is floored at ``atol``.
    """
    assert len(actual) == len(expected)
    for part, (got, want) in enumerate(zip(actual, expected, strict=True)):
        assert len(got) == len(want), f"part {part}: {len(got)} != {len(want)}"
        for i, (a, e) in enumerate(zip(got, want, strict=True)):
            error = abs(a - e) / max(abs(a), abs(e), atol)
            assert error < rtol, f"part {part}, cell {i}: {a!r} != {e!r}"
