"""Tests for normalization layers (BatchNorm1d, LayerNorm)."""

import math
from fractions import Fraction

from coding_adventures_test_bootstrap import (
    FuzzOptions,
    PbtOptions,
    check_property,
    fuzz_function,
    gen_int,
)
from ml_framework_core import Tensor, no_grad

from ml_framework_torch.nn.normalization import BatchNorm1d, LayerNorm


def _close_vector(actual: list[float], expected: list[float], tolerance: float) -> None:
    assert len(actual) == len(expected)
    for index, (value, target) in enumerate(zip(actual, expected, strict=True)):
        assert abs(value - target) <= tolerance, (
            f"coordinate {index}: got {value}, expected {target}"
        )


def _batch_norm_reference(
    x: list[float],
    weight: list[float],
    bias: list[float],
    upstream: list[float],
    eps: float,
    training: bool,
    running_mean: list[float],
    running_var: list[float],
) -> tuple[list[float], list[float]]:
    rows, features = len(x) // len(weight), len(weight)
    means = [0.0] * features
    variances = [0.0] * features
    if training:
        for row in range(rows):
            for col in range(features):
                means[col] += x[row * features + col] / rows
        for row in range(rows):
            for col in range(features):
                delta = x[row * features + col] - means[col]
                variances[col] += delta * delta / rows
    else:
        means = running_mean.copy()
        variances = running_var.copy()
    normalized = [0.0] * len(x)
    output = [0.0] * len(x)
    for row in range(rows):
        for col in range(features):
            index = row * features + col
            normalized[index] = (x[index] - means[col]) / math.sqrt(
                variances[col] + eps
            )
            output[index] = weight[col] * normalized[index] + bias[col]
    return output, normalized


def _layer_norm_reference(
    x: list[float], weight: list[float], bias: list[float], eps: float
) -> tuple[list[float], list[float], list[float]]:
    rows, features = len(x) // len(weight), len(weight)
    normalized = [0.0] * len(x)
    inverse_stds = [0.0] * rows
    output = [0.0] * len(x)
    for row in range(rows):
        start = row * features
        values = x[start : start + features]
        mean = sum(values) / features
        variance = sum((value - mean) ** 2 for value in values) / features
        inverse_stds[row] = 1.0 / math.sqrt(variance + eps)
        for col in range(features):
            index = start + col
            normalized[index] = (x[index] - mean) * inverse_stds[row]
            output[index] = weight[col] * normalized[index] + bias[col]
    return output, normalized, inverse_stds


def _finite_difference(
    values: list[float], loss, step: float = 1e-5
) -> list[float]:
    result: list[float] = []
    for index, value in enumerate(values):
        plus = values.copy()
        minus = values.copy()
        plus[index] = value + step
        minus[index] = value - step
        result.append((loss(plus) - loss(minus)) / (2 * step))
    return result


def _weighted_loss(output: list[float], upstream: list[float]) -> float:
    return sum(value * grad for value, grad in zip(output, upstream, strict=True))


def _expect_value_error(operation, label: str) -> None:
    try:
        operation()
    except ValueError:
        return
    except Exception as exc:
        raise AssertionError(f"{label}: expected ValueError, got {type(exc).__name__}") from exc
    raise AssertionError(f"{label}: expected ValueError")


class TestBatchNorm1d:
    def test_output_shape(self) -> None:
        bn = BatchNorm1d(4)
        x = Tensor.randn(3, 4)
        y = bn(x)
        assert y.shape == (3, 4)

    def test_normalized_mean_near_zero(self) -> None:
        """After batch norm, each feature should have near-zero mean."""
        bn = BatchNorm1d(4)
        x = Tensor.from_list(
            [
                [10.0, 20.0, 30.0, 40.0],
                [12.0, 22.0, 32.0, 42.0],
                [8.0, 18.0, 28.0, 38.0],
            ]
        )
        y = bn(x)
        # Mean of each feature across batch should be ≈ 0
        for j in range(4):
            col = [y.data[i * 4 + j] for i in range(3)]
            mean = sum(col) / 3
            assert abs(mean) < 1e-4

    def test_running_stats_updated(self) -> None:
        bn = BatchNorm1d(2)
        x = Tensor.from_list([[1.0, 2.0], [3.0, 4.0]])
        bn(x)  # forward updates running stats
        # Running mean should no longer be all zeros
        assert bn.running_mean.data[0] != 0.0

    def test_eval_mode_uses_running_stats(self) -> None:
        bn = BatchNorm1d(2)
        # Train to update running stats
        x = Tensor.from_list([[1.0, 2.0], [3.0, 4.0]])
        bn(x)

        # Switch to eval
        bn.eval()
        y1 = bn(x)
        y2 = bn(x)
        # Results should be identical in eval mode
        for a, b in zip(y1.data, y2.data):
            assert abs(a - b) < 1e-6

    def test_invalid_ndim(self) -> None:
        bn = BatchNorm1d(4)
        try:
            bn(Tensor.randn(4))  # 1-D, not 2-D
            assert False, "Should raise"
        except ValueError:
            pass

    def test_wrong_features(self) -> None:
        bn = BatchNorm1d(4)
        try:
            bn(Tensor.randn(3, 5))  # 5 features, expected 4
            assert False, "Should raise"
        except ValueError:
            pass

    def test_parameters(self) -> None:
        bn = BatchNorm1d(4)
        params = list(bn.parameters())
        assert len(params) == 2  # weight and bias

    def test_repr(self) -> None:
        r = repr(BatchNorm1d(64))
        assert "BatchNorm1d" in r
        assert "64" in r


class TestLayerNorm:
    def test_output_shape(self) -> None:
        ln = LayerNorm(4)
        x = Tensor.randn(3, 4)
        y = ln(x)
        assert y.shape == (3, 4)

    def test_normalized_per_sample(self) -> None:
        """Each sample should have near-zero mean after LayerNorm."""
        ln = LayerNorm(4)
        x = Tensor.from_list(
            [
                [10.0, 20.0, 30.0, 40.0],
                [1.0, 2.0, 3.0, 4.0],
            ]
        )
        y = ln(x)
        # Each row should have near-zero mean
        for i in range(2):
            row = [y.data[i * 4 + j] for j in range(4)]
            mean = sum(row) / 4
            assert abs(mean) < 1e-4

    def test_same_in_train_and_eval(self) -> None:
        """LayerNorm should behave identically in train and eval."""
        ln = LayerNorm(3)
        x = Tensor.from_list([[1.0, 2.0, 3.0]])

        ln.train()
        y_train = ln(x)

        ln.eval()
        y_eval = ln(x)

        for a, b in zip(y_train.data, y_eval.data):
            assert abs(a - b) < 1e-6

    def test_invalid_ndim(self) -> None:
        ln = LayerNorm(4)
        try:
            ln(Tensor.randn(4))
            assert False, "Should raise"
        except ValueError:
            pass

    def test_wrong_features(self) -> None:
        ln = LayerNorm(4)
        try:
            ln(Tensor.randn(3, 5))
            assert False, "Should raise"
        except ValueError:
            pass

    def test_parameters(self) -> None:
        ln = LayerNorm(4)
        params = list(ln.parameters())
        assert len(params) == 2  # weight and bias

    def test_repr(self) -> None:
        r = repr(LayerNorm(512))
        assert "LayerNorm" in r
        assert "512" in r


class TestNormalizationAutograd:
    def test_batch_norm_training_input_and_affine_gradients(self) -> None:
        initial_x = [1.0, -2.0, 3.0, 0.0, 2.0, 5.0]
        initial_weight = [1.7, -0.6]
        initial_bias = [0.25, -1.2]
        upstream = [0.5, -1.0, 2.0, 0.25, -0.75, 1.5]
        eps, momentum = 1e-4, 0.3
        initial_mean, initial_var = [0.2, -0.4], [1.3, 0.8]

        layer = BatchNorm1d(2, eps=eps, momentum=momentum)
        layer.weight.data = initial_weight.copy()
        layer.bias.data = initial_bias.copy()
        layer.running_mean = Tensor(initial_mean.copy(), (2,))
        layer.running_var = Tensor(initial_var.copy(), (2,))
        x = Tensor.from_list(
            [initial_x[:2], initial_x[2:4], initial_x[4:]], requires_grad=True
        )

        result = layer(x)
        _, normalized = _batch_norm_reference(
            initial_x,
            initial_weight,
            initial_bias,
            upstream,
            eps,
            True,
            initial_mean,
            initial_var,
        )
        try:
            result.backward(Tensor.from_list([upstream[:2], upstream[2:4], upstream[4:]]))
        except RuntimeError as exc:
            raise AssertionError(f"BatchNorm public backward did not reach leaves: {exc}") from exc

        assert x.grad is not None, "BatchNorm input gradient is missing"
        assert layer.weight.grad is not None, "BatchNorm weight gradient is missing"
        assert layer.bias.grad is not None, "BatchNorm bias gradient is missing"

        rows, features = 3, 2
        grad_x = [0.0] * len(initial_x)
        grad_weight = [0.0] * features
        grad_bias = [0.0] * features
        inv_std = [0.0] * features
        for col in range(features):
            mean_g = sum(upstream[row * features + col] for row in range(rows)) / rows
            mean_gz = sum(
                upstream[row * features + col] * normalized[row * features + col]
                for row in range(rows)
            ) / rows
            mean = sum(initial_x[row * features + col] for row in range(rows)) / rows
            variance = sum(
                (initial_x[row * features + col] - mean) ** 2 for row in range(rows)
            ) / rows
            inv_std[col] = 1.0 / math.sqrt(variance + eps)
            for row in range(rows):
                index = row * features + col
                grad_x[index] = initial_weight[col] * inv_std[col] * (
                    upstream[index] - mean_g - normalized[index] * mean_gz
                )
                grad_weight[col] += upstream[index] * normalized[index]
                grad_bias[col] += upstream[index]

        for actual, expected in (
            (x.grad.data, grad_x),
            (layer.weight.grad.data, grad_weight),
            (layer.bias.grad.data, grad_bias),
        ):
            _close_vector(actual, expected, 1e-10)

        def loss_x(candidate: list[float]) -> float:
            y, _ = _batch_norm_reference(
                candidate, initial_weight, initial_bias, upstream, eps, True,
                initial_mean, initial_var
            )
            return _weighted_loss(y, upstream)

        def loss_weight(candidate: list[float]) -> float:
            y, _ = _batch_norm_reference(
                initial_x, candidate, initial_bias, upstream, eps, True,
                initial_mean, initial_var
            )
            return _weighted_loss(y, upstream)

        def loss_bias(candidate: list[float]) -> float:
            y, _ = _batch_norm_reference(
                initial_x, initial_weight, candidate, upstream, eps, True,
                initial_mean, initial_var
            )
            return _weighted_loss(y, upstream)

        _close_vector(x.grad.data, _finite_difference(initial_x, loss_x), 2e-8)
        _close_vector(
            layer.weight.grad.data, _finite_difference(initial_weight, loss_weight), 2e-8
        )
        _close_vector(
            layer.bias.grad.data, _finite_difference(initial_bias, loss_bias), 2e-8
        )

        # One training call updates population running statistics exactly once.
        for col in range(features):
            mean = sum(initial_x[row * features + col] for row in range(rows)) / rows
            variance = sum(
                (initial_x[row * features + col] - mean) ** 2 for row in range(rows)
            ) / rows
            assert abs(layer.running_mean.data[col] - ((1 - momentum) * initial_mean[col] + momentum * mean)) < 1e-12
            assert abs(layer.running_var.data[col] - ((1 - momentum) * initial_var[col] + momentum * variance)) < 1e-12

    def test_batch_norm_evaluation_uses_fixed_running_statistics(self) -> None:
        values = [1.0, -2.0, 3.0, 0.0, 2.0, 5.0]
        weight, bias = [1.7, -0.6], [0.25, -1.2]
        upstream = [0.5, -1.0, 2.0, 0.25, -0.75, 1.5]
        eps = 1e-4
        running_mean, running_var = [0.2, -0.4], [1.3, 0.8]
        layer = BatchNorm1d(2, eps=eps)
        layer.eval()
        layer.weight.data = weight.copy()
        layer.bias.data = bias.copy()
        layer.running_mean = Tensor(running_mean.copy(), (2,))
        layer.running_var = Tensor(running_var.copy(), (2,))
        x = Tensor.from_list([values[:2], values[2:4], values[4:]], requires_grad=True)
        result = layer(x)
        _, normalized = _batch_norm_reference(
            values, weight, bias, upstream, eps, False, running_mean, running_var
        )
        try:
            result.backward(Tensor.from_list([upstream[:2], upstream[2:4], upstream[4:]]))
        except RuntimeError as exc:
            raise AssertionError(f"BatchNorm eval backward did not reach leaves: {exc}") from exc
        assert x.grad is not None
        assert layer.weight.grad is not None
        assert layer.bias.grad is not None

        expected_x = [0.0] * len(values)
        expected_weight = [0.0, 0.0]
        expected_bias = [0.0, 0.0]
        for row in range(3):
            for col in range(2):
                index = row * 2 + col
                expected_x[index] = upstream[index] * weight[col] / math.sqrt(
                    running_var[col] + eps
                )
                expected_weight[col] += upstream[index] * normalized[index]
                expected_bias[col] += upstream[index]
        _close_vector(x.grad.data, expected_x, 1e-10)
        _close_vector(layer.weight.grad.data, expected_weight, 1e-10)
        _close_vector(layer.bias.grad.data, expected_bias, 1e-10)
        assert layer.running_mean.data == running_mean
        assert layer.running_var.data == running_var

        # The evaluation objective holds both running buffers fixed for every
        # coordinate probe. Its derivative must not use training reductions.
        def loss(candidate_x, candidate_weight, candidate_bias):
            output, _ = _batch_norm_reference(
                candidate_x, candidate_weight, candidate_bias, upstream, eps,
                False, running_mean, running_var,
            )
            return _weighted_loss(output, upstream)

        _close_vector(
            x.grad.data,
            _finite_difference(values, lambda candidate: loss(candidate, weight, bias)),
            2e-8,
        )
        _close_vector(
            layer.weight.grad.data,
            _finite_difference(weight, lambda candidate: loss(values, candidate, bias)),
            2e-8,
        )
        _close_vector(
            layer.bias.grad.data,
            _finite_difference(bias, lambda candidate: loss(values, weight, candidate)),
            2e-8,
        )

    def test_layer_norm_nonuniform_weight_backward_matches_exact_oracle(self) -> None:
        # Exact rational NN60 fixture: nonuniform gamma is essential to catch
        # moving gamma outside the per-row input-gradient reductions.
        values = [0.0, -4.0, 2.0, 0.0]
        weight, bias = [2.0, -1.0], [0.5, -0.25]
        upstream = [1.0, 2.0, -1.0, 3.0]
        eps = 105.0 / 16.0
        layer = LayerNorm(2, eps=eps)
        layer.weight.data = weight.copy()
        layer.bias.data = bias.copy()
        x = Tensor.from_list([[0.0, -4.0], [2.0, 0.0]], requires_grad=True)
        result = layer(x)
        try:
            result.backward(Tensor.from_list([[1.0, 2.0], [-1.0, 3.0]]))
        except RuntimeError as exc:
            raise AssertionError(f"LayerNorm public backward did not reach leaves: {exc}") from exc
        assert x.grad is not None, "LayerNorm input gradient is missing"
        assert layer.weight.grad is not None, "LayerNorm weight gradient is missing"
        assert layer.bias.grad is not None, "LayerNorm bias gradient is missing"

        expected_x = [840.0 / 2197.0, -840.0 / 2197.0, 210.0 / 1331.0, -210.0 / 1331.0]
        expected_weight = [36.0 / 143.0, -332.0 / 143.0]
        expected_bias = [0.0, 5.0]
        _close_vector(x.grad.data, expected_x, 1e-12)
        _close_vector(layer.weight.grad.data, expected_weight, 1e-12)
        _close_vector(layer.bias.grad.data, expected_bias, 1e-12)
        for row in range(2):
            assert abs(sum(x.grad.data[row * 2 : row * 2 + 2])) <= 1e-12

        def loss_x(candidate: list[float]) -> float:
            output, _, _ = _layer_norm_reference(candidate, weight, bias, eps)
            return _weighted_loss(output, upstream)

        def loss_weight(candidate: list[float]) -> float:
            output, _, _ = _layer_norm_reference(values, candidate, bias, eps)
            return _weighted_loss(output, upstream)

        def loss_bias(candidate: list[float]) -> float:
            output, _, _ = _layer_norm_reference(values, weight, candidate, eps)
            return _weighted_loss(output, upstream)

        _close_vector(x.grad.data, _finite_difference(values, loss_x), 2e-8)
        _close_vector(layer.weight.grad.data, _finite_difference(weight, loss_weight), 2e-8)
        _close_vector(layer.bias.grad.data, _finite_difference(bias, loss_bias), 2e-8)

        # The weight-outside-means mutant is measurably wrong for gamma=[2,-1].
        _, normalized, inv_std = _layer_norm_reference(values, weight, bias, eps)
        mean_g = sum(upstream[:2]) / 2
        mean_gz = sum(upstream[j] * normalized[j] for j in range(2)) / 2
        wrong_dx0 = weight[0] * inv_std[0] * (
            upstream[0] - mean_g - normalized[0] * mean_gz
        )
        assert abs(wrong_dx0 - expected_x[0]) > 0.5

    def test_batch_norm_tracking_accumulation_copy_and_no_grad_state(self) -> None:
        layer = BatchNorm1d(2, momentum=0.5)
        x = Tensor.from_list([[1.0, 2.0], [3.0, 6.0]], requires_grad=True)
        initial_input = x.data.copy()

        with no_grad():
            untracked = layer(x)
        assert not untracked.requires_grad
        assert untracked.grad_fn is None
        assert x.grad is None
        assert layer.weight.grad is None
        assert layer.running_mean.data == [1.0, 2.0]
        assert layer.running_var.data == [1.0, 2.5]

        tracked = layer(x)
        assert tracked.requires_grad
        assert tracked.grad_fn is not None
        tracked.data[0] = 999.0
        assert x.data == initial_input
        upstream = Tensor.from_list([[1.0, -2.0], [0.5, 3.0]])
        tracked.backward(upstream)
        assert x.grad is not None
        assert layer.weight.grad is not None
        assert layer.bias.grad is not None
        first_input_grad = x.grad.data.copy()
        first_weight_grad = layer.weight.grad.data.copy()
        first_bias_grad = layer.bias.grad.data.copy()
        tracked.backward(upstream)
        _close_vector(x.grad.data, [2 * value for value in first_input_grad], 1e-12)
        _close_vector(
            layer.weight.grad.data, [2 * value for value in first_weight_grad], 1e-12
        )
        _close_vector(
            layer.bias.grad.data, [2 * value for value in first_bias_grad], 1e-12
        )
        # Evaluation backward does not update training buffers.
        before = (layer.running_mean.data.copy(), layer.running_var.data.copy())
        layer.eval()
        layer(x).backward(upstream)
        assert (layer.running_mean.data, layer.running_var.data) == before

    def test_normalization_output_and_gradients_keep_their_devices(self) -> None:
        for layer in (BatchNorm1d(2), LayerNorm(2)):
            layer.to("test-device")
            x = Tensor.from_list(
                [[1.0, -2.0], [3.0, 0.5]],
                requires_grad=True,
                device="test-device",
            )
            output = layer(x)
            assert output.device == "test-device"
            output.backward(
                Tensor.from_list(
                    [[1.0, 2.0], [-1.0, 0.5]], device="test-device"
                )
            )
            assert x.grad is not None
            assert x.grad.device == "test-device"
            assert layer.weight.grad is not None
            assert layer.weight.grad.device == "test-device"
            assert layer.bias.grad is not None
            assert layer.bias.grad.device == "test-device"

    def test_normalization_rejects_empty_inputs_and_bad_constructor_options(self) -> None:
        for dimension in (0, -1, True, 2.0):
            _expect_value_error(
                lambda dimension=dimension: BatchNorm1d(dimension),
                f"BatchNorm1d dimension {dimension!r}",
            )
            _expect_value_error(
                lambda dimension=dimension: LayerNorm(dimension),
                f"LayerNorm dimension {dimension!r}",
            )
        for eps in (0.0, -1.0, math.nan, math.inf, True):
            _expect_value_error(lambda eps=eps: BatchNorm1d(2, eps=eps), "BatchNorm eps")
            _expect_value_error(lambda eps=eps: LayerNorm(2, eps=eps), "LayerNorm eps")
        for momentum in (-0.1, 1.1, math.nan, math.inf, True):
            _expect_value_error(
                lambda momentum=momentum: BatchNorm1d(2, momentum=momentum),
                "BatchNorm momentum",
            )

        bn = BatchNorm1d(2)
        before = (bn.running_mean.data.copy(), bn.running_var.data.copy())
        _expect_value_error(lambda: bn(Tensor([], (0, 2))), "empty BatchNorm batch")
        _expect_value_error(lambda: bn(Tensor.from_list([[1.0, 2.0, 3.0]])), "wrong features")
        assert (bn.running_mean.data, bn.running_var.data) == before
        _expect_value_error(lambda: LayerNorm(2)(Tensor([], (0, 2))), "empty LayerNorm batch")
        _expect_value_error(lambda: LayerNorm(2)(Tensor.from_list([[1.0, 2.0, 3.0]])), "wrong features")

    def test_property_layer_norm_is_row_shift_invariant(self) -> None:
        layer = LayerNorm(2, eps=0.25)
        layer.weight.data = [1.5, -0.75]
        layer.bias.data = [0.2, 1.1]
        base = [[-2.0, 3.0], [4.0, -1.0]]

        def invariant(shift: int) -> bool:
            original = layer(Tensor.from_list(base))
            shifted = layer(
                Tensor.from_list(
                    [[base[row][col] + shift for col in range(2)] for row in range(2)]
                )
            )
            return all(
                abs(a - b) < 1e-12
                for a, b in zip(original.data, shifted.data, strict=True)
            )

        verdict = check_property(
            21131,
            gen_int(-100, 100),
            invariant,
            PbtOptions(num_tests=64, ci=False),
        )
        assert verdict.passed, verdict.message

    def test_bounded_fuzz_of_public_normalization_backward(self) -> None:
        layer = LayerNorm(2)
        layer.weight.data = [1.25, -0.5]
        layer.bias.data = [0.1, -0.3]

        def target(raw: bytes) -> None:
            padded = (raw + b"\x00\x01\x02\x03")[:4]
            values = [(value - 127.0) / 32.0 for value in padded]
            upstream = [1.0 + value / 255.0 for value in padded]
            x = Tensor.from_list([values[:2], values[2:]], requires_grad=True)
            output = layer(x)
            output.backward(Tensor.from_list([upstream[:2], upstream[2:]]))
            assert x.grad is not None
            assert layer.weight.grad is not None
            assert layer.bias.grad is not None
            assert all(math.isfinite(value) for value in output.data)
            assert all(math.isfinite(value) for value in x.grad.data)

        report = fuzz_function(
            target,
            [b"", b"\x00\x00\x00\x00", b"\xff\xff\xff\xff"],
            FuzzOptions(
                max_iterations=64,
                seed=21131,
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


class TestNormalizationStateBoundaries:
    def test_running_buffers_stay_outside_parameters_and_autograd(self) -> None:
        layer = BatchNorm1d(2)
        layer.eval()
        buffers = (layer.running_mean, layer.running_var)
        parameters = list(layer.parameters())
        assert len(parameters) == 2
        assert parameters[0] is layer.weight
        assert parameters[1] is layer.bias
        assert all(all(buffer is not param for param in parameters) for buffer in buffers)
        x = Tensor.from_list([[1.0, -2.0], [3.0, 0.5]], requires_grad=True)
        layer(x).backward(Tensor.from_list([[1.0, 2.0], [-1.0, 0.5]]))
        for buffer in buffers:
            assert not buffer.requires_grad
            assert buffer.grad_fn is None
            assert buffer.grad is None
        assert layer.running_mean is buffers[0]
        assert layer.running_var is buffers[1]

    def test_layer_norm_modes_have_identical_values_and_gradients(self) -> None:
        layer = LayerNorm(3, eps=0.25)
        layer.weight.data = [2.0, -1.0, 0.5]
        layer.bias.data = [0.25, 1.0, -0.75]
        snapshots = []
        for training in (True, False):
            layer.train(training)
            layer.weight.grad = None
            layer.bias.grad = None
            x = Tensor.from_list([[0.0, -4.0, 2.0], [2.0, 0.0, 3.0]], requires_grad=True)
            output = layer(x)
            output.backward(Tensor.from_list([[1.0, 2.0, -1.0], [-1.0, 3.0, 0.5]]))
            assert x.grad is not None
            assert layer.weight.grad is not None
            assert layer.bias.grad is not None
            snapshots.append((output.data, x.grad.data, layer.weight.grad.data, layer.bias.grad.data))
        assert snapshots[0] == snapshots[1]

    def test_degenerate_reduction_dimensions_have_finite_gradients(self) -> None:
        # A singleton batch has zero training input derivative in BatchNorm;
        # one feature has zero input derivative in LayerNorm. Eps stays positive.
        for layer, values in (
            (BatchNorm1d(2), [[2.0, -3.0]]),
            (LayerNorm(1), [[2.0], [-3.0]]),
        ):
            x = Tensor.from_list(values, requires_grad=True)
            output = layer(x)
            output.backward(Tensor.ones(*output.shape))
            assert x.grad is not None
            assert layer.weight.grad is not None
            assert layer.bias.grad is not None
            _close_vector(x.grad.data, [0.0] * x.numel, 1e-12)
            assert all(math.isfinite(value) for value in output.data)


class TestNormalizationNumericBoundary:
    def test_epsilon_rejects_conversion_overflow_with_value_error(self) -> None:
        for layer in (BatchNorm1d, LayerNorm):
            for value in (2**4096, -(2**4096)):
                _expect_value_error(lambda layer=layer, value=value: layer(2, eps=value), "epsilon overflow")

    def test_epsilon_rejects_positive_fraction_underflow(self) -> None:
        for layer in (BatchNorm1d, LayerNorm):
            _expect_value_error(
                lambda layer=layer: layer(2, eps=Fraction(1, 2**4096)),
                "positive epsilon rounds to zero",
            )

    def test_momentum_checks_original_range_before_rounding(self) -> None:
        for value in (
            2**4096, -(2**4096), Fraction(-1, 2**4096),
            Fraction(2**4096 + 1, 2**4096),
        ):
            _expect_value_error(lambda value=value: BatchNorm1d(2, momentum=value), "momentum range")
        # These two rationals round inside the closed interval, but their
        # original exact values lie outside it. A conversion-first mutant loses
        # the distinction; zero and one themselves must remain accepted.
        assert float(Fraction(-1, 2**4096)) == 0.0
        assert float(Fraction(2**4096 + 1, 2**4096)) == 1.0

    def test_fraction_momentum_bounds_do_not_round_into_acceptance(self) -> None:
        for value in (Fraction(-1, 2**4096), Fraction(2**4096 + 1, 2**4096)):
            _expect_value_error(
                lambda value=value: BatchNorm1d(2, momentum=value), "original rational momentum"
            )

    def test_supported_fractions_are_normalized_and_constant_forward_is_finite(self) -> None:
        for layer in (BatchNorm1d, LayerNorm):
            for eps in (Fraction(1, 4), Fraction(1, 2**1074), 2**1023):
                model = layer(2, eps=eps)
                assert type(model.eps) is float
                assert model.eps > 0 and math.isfinite(model.eps)
                output = model(Tensor.from_list([[3.0, 3.0], [3.0, 3.0]]))
                assert output.data == [0.0] * 4
        for momentum in (0, 1, Fraction(1, 3), Fraction(1, 2**4096)):
            model = BatchNorm1d(2, momentum=momentum)
            assert type(model.momentum) is float
            assert model.momentum == float(momentum)

    def test_bounded_exponent_domain_matches_binary64_boundaries(self) -> None:
        # Independent binary64 limits: powers of two through2**1023 remain
        # finite; the least positive subnormal is2**-1074. Exercise both sides
        # with 65 generated exponents plus explicit adjacent boundaries.
        exponents = sorted(set(range(0, 4097, 64)) | {1023, 1024, 1074, 1075})
        for exponent in exponents:
            for layer in (BatchNorm1d, LayerNorm):
                large, small = 2**exponent, Fraction(1, 2**exponent)
                if exponent <= 1023:
                    assert math.isfinite(layer(2, eps=large).eps)
                else:
                    _expect_value_error(lambda layer=layer, large=large: layer(2, eps=large), "large epsilon")
                if exponent <= 1074:
                    assert layer(2, eps=small).eps > 0
                else:
                    _expect_value_error(lambda layer=layer, small=small: layer(2, eps=small), "small epsilon")

    def test_unsupported_conversion_and_non_real_inputs_are_value_errors(self) -> None:
        class OverflowConversion(float):
            def __float__(self) -> float:
                raise OverflowError("conversion unsupported")

        class NonFiniteConversion(float):
            def __float__(self) -> float:
                return math.inf

        for value in (True, False, None, "0.1", 1j, math.nan, math.inf, -math.inf,
                      OverflowConversion(0.5), NonFiniteConversion(0.5)):
            for layer in (BatchNorm1d, LayerNorm):
                _expect_value_error(lambda layer=layer, value=value: layer(2, eps=value), "epsilon type/conversion")
            _expect_value_error(
                lambda value=value: BatchNorm1d(2, momentum=value), "momentum type/conversion"
            )
