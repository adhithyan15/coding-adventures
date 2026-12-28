"""
================================================================
test_rust_backend_fallback — the pure-Python accelerator
================================================================

``RustAccel(None)`` is what a machine without the C extension gets.  These
tests pass it in, so they exercise the pure-Python kernels on every machine,
installed extension or not.  Nothing global is changed to make that happen.
"""

from __future__ import annotations

import inspect
import math
import unittest
from dataclasses import FrozenInstanceError

from ml_framework_core import (
    DEFAULT_ACCEL,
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
    load_rust_extension,
)

PURE = RustAccel(None)


def _t(data: list[float], *shape: int, grad: bool = False) -> Tensor:
    return Tensor(data, shape or (len(data),), requires_grad=grad)


class PurePredicateTests(unittest.TestCase):
    """With no extension, every predicate says no and every kernel refuses."""

    def test_predicates_are_false_however_large(self) -> None:
        huge = 10_000_000
        self.assertFalse(PURE.available)
        self.assertFalse(PURE.should_use_rust_for_matmul(1024, 1024, 1024))
        self.assertFalse(PURE.should_use_rust_for_elementwise(huge))
        self.assertFalse(PURE.should_use_rust_for_reduction(huge))
        self.assertFalse(PURE.should_use_rust_for_activation(huge))
        self.assertFalse(PURE.should_use_rust_for_backward_broadcast(huge))

    def test_every_kernel_raises(self) -> None:
        """Defence in depth: skipping the predicate cannot yield wrong data."""
        a = _t([1.0, 2.0, 3.0, 4.0], 2, 2)
        v = [1.0, 1.0]
        calls = {
            "matmul_via_rust": (a, a),
            "add_via_rust": (a, a),
            "sub_via_rust": (a, a),
            "mul_via_rust": (a, a),
            "div_via_rust": (a, a),
            "neg_via_rust": (a,),
            "abs_via_rust": (a,),
            "sum_via_rust": (a,),
            "mean_via_rust": (a,),
            "sum_axis_via_rust": (a, 0, False),
            "mean_axis_via_rust": (a, 0, False),
            "tanh_via_rust": (a,),
            "relu_via_rust": (a,),
            "sigmoid_via_rust": (a,),
            "softmax_via_rust": (a, 0),
            "gelu_via_rust": (a,),
            "pow_via_rust": (a, 2.0),
            "sum_backward_reduce_all_via_rust": (1.0, (2,)),
            "mean_backward_reduce_all_via_rust": (1.0, (2,), 2),
            "sum_backward_axis_via_rust": (v, (2, 2), 0),
            "mean_backward_axis_via_rust": (v, (2, 2), 0),
            "tanh_backward_via_rust": (v, v, (2,)),
            "sigmoid_backward_via_rust": (v, v, (2,)),
            "softmax_backward_via_rust": (v, v, (2,), 0),
            "gelu_backward_via_rust": (v, v, (2,)),
            "relu_backward_via_rust": (v, v, (2,)),
            "pow_backward_via_rust": (v, v, 2.0, (2,)),
            "mul_backward_via_rust": (v, v, v, (2,)),
            "div_backward_via_rust": (v, v, v, (2,)),
        }
        public = {n for n in vars(RustAccel) if n.endswith("_via_rust") and n[0] != "_"}
        self.assertEqual(set(calls), public)  # a new kernel must be listed
        for name, args in calls.items():
            with self.assertRaises(RuntimeError, msg=name) as ctx:
                getattr(PURE, name)(*args)
            self.assertIn("Rust backend is not available", str(ctx.exception))


class AcceleratorObjectTests(unittest.TestCase):
    """The object is immutable and the default is bound once."""

    def test_accelerator_is_frozen(self) -> None:
        accel = RustAccel(None)
        with self.assertRaises(FrozenInstanceError):
            accel.extension = object()

    def test_apply_binds_the_default_at_definition(self) -> None:
        parameter = inspect.signature(Function.apply).parameters["accel"]
        self.assertIs(parameter.default, DEFAULT_ACCEL)

    def test_node_remembers_its_accelerator(self) -> None:
        accel = RustAccel(None)
        out = AddFunction.apply(_t([1.0], grad=True), _t([2.0]), accel=accel)
        self.assertIs(out.grad_fn.accel, accel)
        self.assertIs((_t([1.0], grad=True) + 1.0).grad_fn.accel, DEFAULT_ACCEL)

    def test_missing_extension_loads_as_unavailable(self) -> None:
        def not_installed() -> object:
            raise ModuleNotFoundError("coding_adventures_matrix_rust_python")

        self.assertEqual(load_rust_extension(not_installed), (None, False))

    def test_present_extension_loads_as_available(self) -> None:
        extension = object()
        self.assertEqual(load_rust_extension(lambda: extension), (extension, True))


class PureKernelTests(unittest.TestCase):
    """Hand-computed results, forward and backward, on ``RustAccel(None)``."""

    def _check(
        self, fn: type[Function], inputs: list[Tensor], args: tuple, expected: list
    ) -> Tensor:
        out = fn.apply(*inputs, *args, accel=PURE)
        for got, want in zip(out.data, expected, strict=True):
            self.assertAlmostEqual(got, want, places=12)
        return out

    def _grads(self, out: Tensor, seed: list[float], inputs, expected) -> None:
        out.backward(Tensor(seed, out.shape))
        for tensor, want in zip(inputs, expected, strict=True):
            for got, value in zip(tensor.grad.data, want, strict=True):
                self.assertAlmostEqual(got, value, places=10)

    def test_matmul(self) -> None:
        a = _t([1.0, 2.0, 3.0, 4.0], 2, 2, grad=True)
        b = _t([5.0, 6.0, 7.0, 8.0], 2, 2, grad=True)
        out = self._check(MatMulFunction, [a, b], (), [19.0, 22.0, 43.0, 50.0])
        self._grads(out, [1.0] * 4, [a, b], [[11, 15, 11, 15], [4, 4, 6, 6]])

    def test_matmul_above_the_threshold(self) -> None:
        ones = _t([1.0] * 256, 16, 16)
        self._check(MatMulFunction, [ones, ones], (), [16.0] * 256)

    def test_add_sub_neg_abs(self) -> None:
        a, b = _t([1.0, -2.0]), _t([10.0, 20.0])
        self._check(AddFunction, [a, b], (), [11.0, 18.0])
        self._check(SubFunction, [a, b], (), [-9.0, -22.0])
        self._check(NegFunction, [a], (), [-1.0, 2.0])
        self._check(AbsFunction, [a], (), [1.0, 2.0])

    def test_mul(self) -> None:
        a, b = _t([2.0, 3.0], grad=True), _t([4.0, 5.0], grad=True)
        out = self._check(MulFunction, [a, b], (), [8.0, 15.0])
        self._grads(out, [1.0, 1.0], [a, b], [[4, 5], [2, 3]])

    def test_mul_gradient_only_where_asked(self) -> None:
        a, b = _t([2.0, 3.0], grad=True), _t([4.0, 5.0])
        out = MulFunction.apply(a, b, accel=PURE)
        out.backward(_t([1.0, 1.0]))
        self.assertEqual(a.grad.data, [4.0, 5.0])
        self.assertIsNone(b.grad)

    def test_div(self) -> None:
        a, b = _t([1.0, 2.0], grad=True), _t([2.0, 4.0], grad=True)
        out = self._check(DivFunction, [a, b], (), [0.5, 0.5])
        self._grads(out, [1.0, 1.0], [a, b], [[0.5, 0.25], [-0.25, -0.125]])

    def test_pow(self) -> None:
        a = _t([1.0, 2.0, 3.0], grad=True)
        out = self._check(PowFunction, [a], (2.0,), [1.0, 4.0, 9.0])
        self._grads(out, [1.0] * 3, [a], [[2, 4, 6]])

    def test_sum_and_mean_of_everything(self) -> None:
        a = _t([1.0, 2.0, 3.0, 4.0], grad=True)
        out = self._check(SumFunction, [a], (None, False), [10.0])
        self._grads(out, [7.0], [a], [[7.0] * 4])
        b = _t([1.0, 2.0, 3.0, 4.0], grad=True)
        out = self._check(MeanFunction, [b], (None, False), [2.5])
        self._grads(out, [8.0], [b], [[2.0] * 4])

    def test_sum_along_an_axis(self) -> None:
        a = _t([1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 2, 3, grad=True)
        out = self._check(SumFunction, [a], (0, False), [5.0, 7.0, 9.0])
        self.assertEqual(out.shape, (3,))
        self._grads(out, [10.0, 20.0, 30.0], [a], [[10, 20, 30, 10, 20, 30]])
        kept = SumFunction.apply(a, 0, True, accel=PURE)
        self.assertEqual(kept.shape, (1, 3))

    def test_mean_along_an_axis(self) -> None:
        a = _t([1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 2, 3, grad=True)
        out = self._check(MeanFunction, [a], (1, False), [2.0, 5.0])
        self._grads(out, [6.0, 12.0], [a], [[2, 2, 2, 4, 4, 4]])

    def test_relu(self) -> None:
        a = _t([-2.0, -1.0, 0.0, 1.0, 2.0], grad=True)
        out = self._check(ReLUFunction, [a], (), [0.0, 0.0, 0.0, 1.0, 2.0])
        self._grads(out, [1.0] * 5, [a], [[0, 0, 0, 1, 1]])

    def test_tanh(self) -> None:
        values = [0.5, -0.5]
        a = _t(values, grad=True)
        out = self._check(TanhFunction, [a], (), [math.tanh(x) for x in values])
        expected = [1.0 - math.tanh(x) ** 2 for x in values]
        self._grads(out, [1.0, 1.0], [a], [expected])

    def test_sigmoid(self) -> None:
        values = [0.0, 2.0]
        a = _t(values, grad=True)
        y = [1.0 / (1.0 + math.exp(-x)) for x in values]
        out = self._check(SigmoidFunction, [a], (), y)
        self._grads(out, [1.0, 1.0], [a], [[v * (1.0 - v) for v in y]])

    def test_softmax_one_dimension(self) -> None:
        exps = [math.exp(-2.0), math.exp(-1.0), 1.0]
        self._check(
            SoftmaxFunction,
            [_t([1.0, 2.0, 3.0])],
            (0,),
            [e / sum(exps) for e in exps],
        )
        a = _t([1.0, 1.0, 1.0], grad=True)
        out = self._check(SoftmaxFunction, [a], (0,), [1.0 / 3.0] * 3)
        self._grads(out, [1.0] * 3, [a], [[0.0] * 3])

    def test_softmax_rows_sum_to_one(self) -> None:
        a = _t([1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 2, 3)
        out = SoftmaxFunction.apply(a, 1, accel=PURE)
        self.assertAlmostEqual(sum(out.data[0:3]), 1.0, places=12)
        self.assertAlmostEqual(sum(out.data[3:6]), 1.0, places=12)

    def test_gelu(self) -> None:
        root = math.sqrt(2.0 / math.pi)
        coeff = 0.044715

        def inner(x: float) -> float:
            return root * (x + coeff * x * x * x)

        values = [0.0, 1.0, -1.0]
        a = _t(values, grad=True)
        out = self._check(
            GELUFunction,
            [a],
            (),
            [0.5 * x * (1.0 + math.tanh(inner(x))) for x in values],
        )
        expected = [
            0.5 * (1.0 + math.tanh(inner(x)))
            + 0.5
            * x
            * (1.0 - math.tanh(inner(x)) ** 2)
            * root
            * (1.0 + 3.0 * coeff * x * x)
            for x in values
        ]
        self._grads(out, [1.0] * 3, [a], [expected])


if __name__ == "__main__":
    unittest.main()
