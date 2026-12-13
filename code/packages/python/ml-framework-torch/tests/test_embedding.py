"""Embedding lookup and autograd contract tests."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    FuzzOptions,
    PbtOptions,
    check_property,
    fuzz_function,
    gen_int,
)
from ml_framework_core import Tensor

from ml_framework_torch.nn import Embedding


class TestEmbeddingForward:
    def test_lookup_preserves_order_and_returns_owned_storage(self) -> None:
        layer = Embedding(4, 2)
        layer.weight.data = [10.0, 11.0, 20.0, 21.0, 30.0, 31.0, 40.0, 41.0]
        indices = Tensor.from_list([2.0, 0.0, 2.0])

        result = layer(indices)

        assert result.shape == (3, 2)
        assert result.device == indices.device
        assert result.data == [30.0, 31.0, 10.0, 11.0, 30.0, 31.0]
        result.data[0] = -999.0
        assert layer.weight.data[4] == 30.0

    def test_empty_indices_produce_empty_batch(self) -> None:
        result = Embedding(4, 2)(Tensor.from_list([]))
        assert result.shape == (0, 2)
        assert result.data == []

    def test_rejects_non_vector_indices(self) -> None:
        layer = Embedding(4, 2)
        try:
            layer(Tensor.from_list([[0.0]]))
        except ValueError:
            return
        raise AssertionError("expected rank validation")

    def test_rejects_fractional_nonfinite_and_out_of_range_indices(self) -> None:
        layer = Embedding(4, 2)
        for bad in (1.5, math.nan, math.inf):
            try:
                layer(Tensor.from_list([bad]))
            except ValueError:
                pass
            else:
                raise AssertionError(f"expected ValueError for {bad!r}")
        for bad in (-1.0, 4.0):
            try:
                layer(Tensor.from_list([bad]))
            except IndexError:
                pass
            else:
                raise AssertionError(f"expected IndexError for {bad!r}")
        for huge in (10**400, -(10**400)):
            try:
                layer(Tensor([huge], (1,)))
            except IndexError:
                pass
            else:
                raise AssertionError("a huge exact integer must be range-checked")

    def test_rejects_invalid_constructor_dimensions(self) -> None:
        for dimensions in ((0, 2), (4, 0), (True, 2), (4, 2.0)):
            try:
                Embedding(*dimensions)
            except ValueError:
                pass
            else:
                raise AssertionError(f"expected ValueError for {dimensions!r}")


class TestEmbeddingGrad:
    def test_duplicate_indices_scatter_add_and_unused_rows_stay_zero(self) -> None:
        layer = Embedding(4, 2)
        layer.weight.data = [10.0, 11.0, 20.0, 21.0, 30.0, 31.0, 40.0, 41.0]
        result = layer(Tensor.from_list([2.0, 0.0, 2.0]))
        upstream = Tensor.from_list([[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]])

        result.backward(upstream)

        assert layer.weight.grad is not None
        expected = [3.0, 4.0, 0.0, 0.0, 6.0, 8.0, 0.0, 0.0]
        assert layer.weight.grad.data == expected
        # Negative controls: duplicate replacement and a wrong row both fail.
        assert [3.0, 4.0, 0.0, 0.0, 5.0, 6.0, 0.0, 0.0] != expected
        assert [0.0, 0.0, 3.0, 4.0, 6.0, 8.0, 0.0, 0.0] != expected

    def test_index_tensor_is_discrete_and_forward_snapshots_indices(self) -> None:
        layer = Embedding(3, 2)
        layer.weight.data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        indices = Tensor.from_list([1.0], requires_grad=True)
        result = layer(indices)
        indices.data[0] = 2.0

        result.sum().backward()

        assert indices.grad is None
        assert layer.weight.grad is not None
        assert layer.weight.grad.data == [0.0, 0.0, 1.0, 1.0, 0.0, 0.0]

    def test_weight_gradient_matches_central_finite_difference(self) -> None:
        layer = Embedding(3, 2)
        initial = [0.2, -0.4, 0.7, 0.3, -0.1, 0.8]
        layer.weight.data = initial.copy()
        indices = Tensor.from_list([2.0, 0.0, 2.0])
        coeff = Tensor.from_list([[0.3, -0.2], [1.1, 0.5], [-0.4, 0.9]])

        def scalar_loss() -> Tensor:
            return (layer(indices) * coeff).sum()

        scalar_loss().backward()
        assert layer.weight.grad is not None
        analytic = layer.weight.grad.data.copy()
        epsilon = 1e-5
        numeric: list[float] = []
        for position, value in enumerate(initial):
            layer.weight.data[position] = value + epsilon
            plus = scalar_loss().data[0]
            layer.weight.data[position] = value - epsilon
            minus = scalar_loss().data[0]
            layer.weight.data[position] = value
            numeric.append((plus - minus) / (2 * epsilon))

        for actual, expected in zip(analytic, numeric, strict=True):
            assert abs(actual - expected) < 1e-8

    def test_property_single_index_gradient_equals_upstream_row(self) -> None:
        layer = Embedding(4, 2)

        def property_holds(index: int, upstream: int) -> bool:
            layer.weight.grad = None
            result = layer(Tensor.from_list([float(index)]))
            result.backward(Tensor.from_list([float(upstream), float(-upstream)]))
            grad = layer.weight.grad
            if grad is None:
                return False
            expected = [0.0] * 8
            expected[index * 2 : index * 2 + 2] = [float(upstream), float(-upstream)]
            return grad.data == expected

        verdict = check_property(
            20261212,
            gen_int(0, 3).flat_map(
                lambda index: gen_int(-10, 10).map(lambda upstream: (index, upstream))
            ),
            lambda pair: property_holds(*pair),
            PbtOptions(num_tests=64, ci=False),
        )
        assert verdict.passed, verdict.message

    def test_bounded_fuzz_of_public_index_validation(self) -> None:
        layer = Embedding(4, 2)

        def target(raw: bytes) -> None:
            # Bytes map to small integral and out-of-range indices; malformed
            # indices should be rejected, while accepted values must form rows.
            values = [float(value % 6) for value in raw]
            try:
                result = layer(Tensor.from_list(values))
            except (ValueError, IndexError):
                return
            assert result.shape == (len(values), 2)
            assert len(result.data) == 2 * len(values)

        report = fuzz_function(
            target,
            [b"", b"\x00", b"\x03", b"\x04", b"\x05"],
            FuzzOptions(
                max_iterations=64,
                seed=731,
                max_input_len=16,
                base_energy=1,
                minimize_budget=0,
            ),
            coverage="auto",
        )
        assert report.iterations == 64
        assert not report.crashes
        assert report.timeouts == 0
        assert report.ooms == 0
