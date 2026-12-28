"""
================================================================
test_rust_backend_dispatch — the Rust path, with a fake extension
================================================================

Everything on the Python side of the FFI boundary can be checked without
Rust: which sizes dispatch, what bytes go across, what graph is asked for,
what happens to a bad reply, and that backward uses forward's accelerator.
The extension is injected (:mod:`_fake_extension`), never patched in.
"""

from __future__ import annotations

import json
import struct
import unittest

from _cases import CASES, assert_close
from _fake_extension import FakeExtension, f32

from ml_framework_core import (
    AddFunction,
    MatMulFunction,
    MeanFunction,
    RustAccel,
    SumFunction,
    Tensor,
)

PURE = RustAccel(None)


def _eager(extension: object) -> RustAccel:
    """An accelerator that sends even a single cell to ``extension``."""
    return RustAccel(extension, matmul_threshold=0, elementwise_threshold=0)


class ThresholdTests(unittest.TestCase):
    """Production thresholds, probed one below and exactly at."""

    def test_predicates_flip_at_the_threshold(self) -> None:
        accel = RustAccel(FakeExtension())
        self.assertTrue(accel.available)
        self.assertFalse(accel.should_use_rust_for_matmul(1, 1, 4095))
        self.assertTrue(accel.should_use_rust_for_matmul(16, 16, 16))
        for predicate in (
            accel.should_use_rust_for_elementwise,
            accel.should_use_rust_for_reduction,
            accel.should_use_rust_for_activation,
            accel.should_use_rust_for_backward_broadcast,
        ):
            self.assertFalse(predicate(99_999))
            self.assertTrue(predicate(100_000))

    def test_small_work_stays_in_python(self) -> None:
        fake = FakeExtension()
        a = Tensor([1.0] * 4, (2, 2))
        out = MatMulFunction.apply(a, a, accel=RustAccel(fake))
        self.assertEqual(out.data, [2.0] * 4)
        self.assertEqual(fake.envelopes, [])

    def test_large_work_crosses_the_boundary(self) -> None:
        fake = FakeExtension()
        a = Tensor([1.0] * 256, (16, 16))
        out = MatMulFunction.apply(a, a, accel=RustAccel(fake))
        self.assertEqual(out.data, [16.0] * 256)
        self.assertEqual(fake.op_kinds, ["MatMul"])


class ConversionTests(unittest.TestCase):
    """f64 goes out as little-endian f32 and comes back as f32."""

    def test_bytes_and_rounding(self) -> None:
        fake = FakeExtension()
        a, b = Tensor([0.1, 1e-3], (2,)), Tensor([0.2, 3.0], (2,))
        out = AddFunction.apply(a, b, accel=_eager(fake))
        sent = fake.envelopes[0]["inputs"]
        self.assertEqual(sent[0], struct.pack("<2f", 0.1, 1e-3).hex())
        self.assertEqual(sent[1], struct.pack("<2f", 0.2, 3.0).hex())
        self.assertEqual(out.data, [f32(f32(0.1) + f32(0.2)), f32(f32(1e-3) + 3.0)])
        self.assertNotEqual(out.data[0], 0.1 + 0.2)

    def test_output_keeps_shape_and_device(self) -> None:
        a = Tensor([1.0] * 4, (2, 2), device="cuda")
        out = AddFunction.apply(a, a, accel=_eager(FakeExtension()))
        self.assertEqual((out.shape, out.device), ((2, 2), "cuda"))


class BackwardUsesForwardAcceleratorTests(unittest.TestCase):
    """The accelerator travels with the graph node."""

    def test_matmul_backward_makes_two_more_calls(self) -> None:
        fake = FakeExtension()
        a = Tensor([1.0, 2.0, 3.0, 4.0], (2, 2), requires_grad=True)
        b = Tensor([5.0, 6.0, 7.0, 8.0], (2, 2), requires_grad=True)
        out = MatMulFunction.apply(a, b, accel=_eager(fake))
        self.assertEqual(len(fake.envelopes), 1)
        out.backward(Tensor([1.0] * 4, (2, 2)))
        self.assertEqual(fake.op_kinds, ["MatMul"] * 3)
        self.assertEqual(a.grad.data, [11.0, 15.0, 11.0, 15.0])
        self.assertEqual(b.grad.data, [4.0, 4.0, 6.0, 6.0])

    def test_two_accelerators_in_one_graph_stay_separate(self) -> None:
        first, second = FakeExtension(), FakeExtension()
        a = Tensor([1.0, 2.0], (2,), requires_grad=True)
        doubled = AddFunction.apply(a, a, accel=_eager(first))
        total = SumFunction.apply(doubled, None, False, accel=_eager(second))
        total.backward()
        self.assertEqual(first.op_kinds, ["Add"])
        self.assertEqual(second.op_kinds, ["ReduceSum", "Broadcast"])


class EveryOpTests(unittest.TestCase):
    """Each op's graph, forward and backward, gives the pure-Python numbers."""

    def test_each_case_matches_pure_python(self) -> None:
        for name, case in CASES.items():
            with self.subTest(op=name):
                fake = FakeExtension()
                assert_close(case(_eager(fake), 3, 4), case(PURE, 3, 4))
                self.assertTrue(fake.envelopes, f"{name} never reached Rust")


class GraphShapeRegressionTests(unittest.TestCase):
    """Two graphs that ``matrix-ir`` rejected, so large inputs crashed."""

    def test_scalar_broadcast_has_the_target_rank(self) -> None:
        for fn, expected in ((SumFunction, 2.0), (MeanFunction, 0.5)):
            fake = FakeExtension()
            a = Tensor([1.0] * 4, (2, 2), requires_grad=True)
            fn.apply(a, None, False, accel=_eager(fake)).backward(Tensor([2.0], (1,)))
            self.assertEqual(a.grad.data, [expected] * 4)
            source = fake.envelopes[-1]["graph"]["tensors"][0]
            self.assertEqual(source["shape"], [1, 1])

    def test_div_backward_tensor_ids_are_dense(self) -> None:
        fake = FakeExtension()
        _eager(fake).div_backward_via_rust([1.0], [6.0], [2.0], (1,))
        graph = fake.envelopes[0]["graph"]
        self.assertEqual([t["id"] for t in graph["tensors"]], list(range(8)))


class _ShortReply:
    """A broken extension: every output is one byte."""

    def run_graph_on_cpu(self, envelope_json: str) -> str:
        outputs = json.loads(envelope_json)["graph"]["outputs"]
        return json.dumps({"outputs": ["00"] * len(outputs)})


class BadInputTests(unittest.TestCase):
    """A wrong reply or mismatched lengths raise instead of yielding data."""

    def test_short_replies_are_rejected(self) -> None:
        accel = _eager(_ShortReply())
        a = Tensor([1.0, 2.0, 3.0, 4.0], (2, 2))
        v = [1.0, 2.0]
        calls = [
            (accel.matmul_via_rust, (a, a)),
            (accel.add_via_rust, (a, a)),
            (accel.neg_via_rust, (a,)),
            (accel.sum_via_rust, (a,)),
            (accel.sum_axis_via_rust, (a, 0, False)),
            (accel.relu_via_rust, (a,)),
            (accel.sigmoid_via_rust, (a,)),
            (accel.softmax_via_rust, (a, 0)),
            (accel.gelu_via_rust, (a,)),
            (accel.pow_via_rust, (a, 2.0)),
            (accel.sum_backward_reduce_all_via_rust, (1.0, (2,))),
            (accel.sum_backward_axis_via_rust, (v, (2, 2), 0)),
            (accel.tanh_backward_via_rust, (v, v, (2,))),
            (accel.sigmoid_backward_via_rust, (v, v, (2,))),
            (accel.softmax_backward_via_rust, (v, v, (2,), 0)),
            (accel.gelu_backward_via_rust, (v, v, (2,))),
            (accel.relu_backward_via_rust, (v, v, (2,))),
            (accel.pow_backward_via_rust, (v, v, 2.0, (2,))),
            (accel.mul_backward_via_rust, (v, v, v, (2,))),
            (accel.div_backward_via_rust, (v, v, v, (2,))),
        ]
        for method, args in calls:
            with self.assertRaises(RuntimeError, msg=method.__name__) as ctx:
                method(*args)
            self.assertIn("expected", str(ctx.exception))

    def test_length_mismatches_are_rejected(self) -> None:
        fake = FakeExtension()
        accel = _eager(fake)
        two, one = [1.0, 2.0], [1.0]
        calls = [
            (accel.tanh_backward_via_rust, (two, one, (2,))),
            (accel.sigmoid_backward_via_rust, (two, one, (2,))),
            (accel.softmax_backward_via_rust, (two, one, (2,), 0)),
            (accel.gelu_backward_via_rust, (two, one, (2,))),
            (accel.relu_backward_via_rust, (two, one, (2,))),
            (accel.pow_backward_via_rust, (two, one, 2.0, (2,))),
            (accel.mul_backward_via_rust, (two, two, one, (2,))),
            (accel.div_backward_via_rust, (two, one, two, (2,))),
            (accel.sum_backward_axis_via_rust, (two, (2, 3), 0)),
        ]
        for method, args in calls:
            with self.assertRaises(RuntimeError, msg=method.__name__):
                method(*args)
        self.assertEqual(fake.envelopes, [])  # rejected before crossing
