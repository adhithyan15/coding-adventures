"""
================================================================
NORMALIZATION LAYERS — KEEPING ACTIVATIONS WELL-BEHAVED
================================================================

As data flows through deep networks, activation distributions can
shift dramatically (a phenomenon called "internal covariate shift").
Normalization layers fix this by re-centering and re-scaling
activations to have mean ≈ 0 and variance ≈ 1.

=== BatchNorm ===

Normalizes across the BATCH dimension:
    For each feature: mean and variance computed over all samples

    Input shape: (batch, features)
    Statistics: computed over dim 0 (batch)

    normalized = (x - mean) / sqrt(var + eps)
    output = gamma * normalized + beta

Where gamma (scale) and beta (shift) are learnable parameters.
This lets the network undo the normalization if it wants to.

During training: uses batch statistics
During evaluation: uses running averages collected during training

=== LayerNorm ===

Normalizes across the FEATURE dimension (within each sample):
    For each sample: mean and variance computed over all features

    Input shape: (batch, features)
    Statistics: computed over dim 1 (features)

LayerNorm is preferred in transformers because it doesn't depend
on batch size and works the same in training and evaluation.

================================================================
"""

from __future__ import annotations

import math
from numbers import Real

from ml_framework_core import Function, Parameter, Tensor

from .module import Module


class _BatchNorm1dFunction(Function):
    """Autograd boundary for the two-dimensional BatchNorm1d operation."""

    def forward(
        self,
        x: Tensor,
        weight: Tensor,
        bias: Tensor,
        mean: Tensor,
        variance: Tensor,
        eps: float,
        training: bool,
    ) -> Tensor:
        rows, features = x.shape
        normalized = [0.0] * x.numel
        inverse_std = [0.0] * features
        output = [0.0] * x.numel
        for col in range(features):
            inverse_std[col] = 1.0 / math.sqrt(variance.data[col] + eps)
        for row in range(rows):
            for col in range(features):
                index = row * features + col
                normalized[index] = (x.data[index] - mean.data[col]) * inverse_std[col]
                output[index] = weight.data[col] * normalized[index] + bias.data[col]

        # Backward uses the values from this forward even if callers later
        # mutate the input or affine parameter data in place.
        self.save_for_backward(x, weight, bias)
        self.saved_metadata.update(
            rows=rows,
            features=features,
            inverse_std=tuple(inverse_std),
            normalized=tuple(normalized),
            weight=tuple(weight.data),
            training=training,
        )
        return Tensor(output, x.shape, device=x.device)

    def backward(self, grad_output: Tensor) -> tuple[Tensor | None, ...]:
        input_tensor, weight_tensor, bias_tensor = self.saved_tensors
        normalized = self.saved_metadata["normalized"]
        weight_snapshot = self.saved_metadata["weight"]
        rows = self.saved_metadata["rows"]
        features = self.saved_metadata["features"]
        inverse_std = self.saved_metadata["inverse_std"]
        training = self.saved_metadata["training"]
        grad_x = [0.0] * grad_output.numel
        grad_weight = [0.0] * features
        grad_bias = [0.0] * features

        for col in range(features):
            mean_grad = sum(
                grad_output.data[row * features + col] for row in range(rows)
            ) / rows
            mean_grad_normalized = sum(
                grad_output.data[row * features + col]
                * normalized[row * features + col]
                for row in range(rows)
            ) / rows
            for row in range(rows):
                index = row * features + col
                grad = grad_output.data[index]
                grad_weight[col] += grad * normalized[index]
                grad_bias[col] += grad
                if training:
                    grad_x[index] = weight_snapshot[col] * inverse_std[col] * (
                        grad - mean_grad - normalized[index] * mean_grad_normalized
                    )
                else:
                    grad_x[index] = (
                        grad * weight_snapshot[col] * inverse_std[col]
                    )

        return (
            Tensor(grad_x, grad_output.shape, device=input_tensor.device)
            if self._input_requires_grad[0]
            else None,
            Tensor(grad_weight, weight_tensor.shape, device=weight_tensor.device)
            if self._input_requires_grad[1]
            else None,
            Tensor(grad_bias, bias_tensor.shape, device=bias_tensor.device)
            if self._input_requires_grad[2]
            else None,
            None,
            None,
            None,
            None,
        )


class _LayerNormFunction(Function):
    """Autograd boundary for LayerNorm across each row's feature axis."""

    def forward(self, x: Tensor, weight: Tensor, bias: Tensor, eps: float) -> Tensor:
        rows, features = x.shape
        normalized = [0.0] * x.numel
        inverse_std = [0.0] * rows
        output = [0.0] * x.numel
        for row in range(rows):
            start = row * features
            values = x.data[start : start + features]
            mean = sum(values) / features
            variance = sum((value - mean) ** 2 for value in values) / features
            inverse_std[row] = 1.0 / math.sqrt(variance + eps)
            for col in range(features):
                index = start + col
                normalized[index] = (x.data[index] - mean) * inverse_std[row]
                output[index] = weight.data[col] * normalized[index] + bias.data[col]

        self.save_for_backward(x, weight, bias)
        self.saved_metadata.update(
            rows=rows,
            features=features,
            inverse_std=tuple(inverse_std),
            normalized=tuple(normalized),
            weight=tuple(weight.data),
        )
        return Tensor(output, x.shape, device=x.device)

    def backward(self, grad_output: Tensor) -> tuple[Tensor | None, ...]:
        input_tensor, weight_tensor, bias_tensor = self.saved_tensors
        normalized = self.saved_metadata["normalized"]
        weight_snapshot = self.saved_metadata["weight"]
        rows = self.saved_metadata["rows"]
        features = self.saved_metadata["features"]
        inverse_std = self.saved_metadata["inverse_std"]
        grad_x = [0.0] * grad_output.numel
        grad_weight = [0.0] * features
        grad_bias = [0.0] * features

        for row in range(rows):
            start = row * features
            q = [
                weight_snapshot[col] * grad_output.data[start + col]
                for col in range(features)
            ]
            mean_q = sum(q) / features
            mean_qz = sum(q[col] * normalized[start + col] for col in range(features)) / features
            for col in range(features):
                index = start + col
                grad_x[index] = inverse_std[row] * (
                    q[col] - mean_q - normalized[index] * mean_qz
                )
                grad_weight[col] += grad_output.data[index] * normalized[index]
                grad_bias[col] += grad_output.data[index]

        return (
            Tensor(grad_x, grad_output.shape, device=input_tensor.device)
            if self._input_requires_grad[0]
            else None,
            Tensor(grad_weight, weight_tensor.shape, device=weight_tensor.device)
            if self._input_requires_grad[1]
            else None,
            Tensor(grad_bias, bias_tensor.shape, device=bias_tensor.device)
            if self._input_requires_grad[2]
            else None,
            None,
        )


def _finite_real_float(value: Real, name: str) -> float:
    """Normalize a supported scalar without formatting hostile huge values."""
    if isinstance(value, bool) or not isinstance(value, Real):
        raise ValueError(f"{name} must be a finite real number")  # noqa: TRY004 -- NN60 requires ValueError for constructor types.
    try:
        normalized = float(value)
    except (OverflowError, TypeError, ValueError):
        raise ValueError(f"{name} must convert to a finite float") from None
    if not math.isfinite(normalized):
        raise ValueError(f"{name} must convert to a finite float")
    return normalized


def _validate_eps(eps: float) -> float:
    # A positive rational can round to zero. Check the binary64 value actually
    # used by forward, otherwise the supposed stabilizer permits division by0.
    normalized = _finite_real_float(eps, "eps")
    if normalized <= 0:
        raise ValueError("eps must convert to a strictly positive finite float")
    return normalized


def _validate_momentum(momentum: float) -> float:
    # Check the original value first: tiny negatives and values just above1
    # can round into the closed interval, disguising an out-of-range argument.
    if (
        isinstance(momentum, bool)
        or not isinstance(momentum, Real)
        or not 0 <= momentum <= 1
    ):
        raise ValueError("momentum must be a finite real number in [0, 1]")
    return _finite_real_float(momentum, "momentum")


def _validate_dimension(value: int, name: str) -> None:
    if type(value) is not int or value <= 0:
        raise ValueError(f"{name} must be a positive integer")


class BatchNorm1d(Module):
    """Batch Normalization over a 1-D input (batch of feature vectors).

    For each feature, computes:
        y = gamma * (x - mean) / sqrt(var + eps) + beta

    Args:
        num_features: Number of features (size of dim 1)
        eps: Small constant for numerical stability. Default: 1e-5
        momentum: Factor for running statistics update. Default: 0.1

    The running mean and variance are updated during training:
        running_mean = (1 - momentum) * running_mean + momentum * batch_mean
        running_var  = (1 - momentum) * running_var  + momentum * batch_var

    Example:
        bn = BatchNorm1d(64)
        x = Tensor.randn(32, 64)  # batch of 32, 64 features each
        y = bn(x)                 # normalized output, same shape
    """

    def __init__(
        self,
        num_features: int,
        eps: float = 1e-5,
        momentum: float = 0.1,
    ) -> None:
        super().__init__()
        _validate_dimension(num_features, "num_features")
        eps = _validate_eps(eps)
        momentum = _validate_momentum(momentum)
        object.__setattr__(self, "num_features", num_features)
        object.__setattr__(self, "eps", eps)
        object.__setattr__(self, "momentum", momentum)

        # Learnable parameters: scale (gamma) and shift (beta)
        # Initialized to gamma=1, beta=0 so the layer starts as identity
        self.weight = Parameter(Tensor.ones(num_features))  # gamma
        self.bias = Parameter(Tensor.zeros(num_features))  # beta

        # Running statistics (not learnable, not Parameters)
        # These track the global mean/var across all training batches
        object.__setattr__(self, "running_mean", Tensor.zeros(num_features))
        object.__setattr__(self, "running_var", Tensor.ones(num_features))

    def forward(self, x: Tensor) -> Tensor:
        """Normalize input using batch or running statistics.

        Shape: (batch_size, num_features) → (batch_size, num_features)

        During training:
            1. Compute mean and var across the batch (dim 0)
            2. Normalize: (x - mean) / sqrt(var + eps)
            3. Scale and shift: gamma * normalized + beta
            4. Update running statistics

        During eval:
            1. Use running_mean and running_var instead of batch stats
            2. Normalize, scale, and shift as above
        """
        if x.ndim != 2:
            raise ValueError(
                f"BatchNorm1d expects 2-D input (batch, features), got {x.ndim}-D"
            )

        batch_size, features = x.shape
        if batch_size == 0:
            raise ValueError("BatchNorm1d does not accept an empty batch")
        if features != self.num_features:
            raise ValueError(f"Expected {self.num_features} features, got {features}")

        if self.training:
            mean = [0.0] * features
            for i in range(batch_size):
                for j in range(features):
                    mean[j] += x.data[i * features + j]
            mean = [m / batch_size for m in mean]

            var = [0.0] * features
            for i in range(batch_size):
                for j in range(features):
                    diff = x.data[i * features + j] - mean[j]
                    var[j] += diff * diff
            var = [v / batch_size for v in var]

            mom = self.momentum
            new_rm = [
                (1 - mom) * r + mom * m for r, m in zip(self.running_mean.data, mean)
            ]
            new_rv = [
                (1 - mom) * r + mom * v for r, v in zip(self.running_var.data, var)
            ]
            object.__setattr__(
                self,
                "running_mean",
                Tensor(new_rm, (features,)),
            )
            object.__setattr__(
                self,
                "running_var",
                Tensor(new_rv, (features,)),
            )
        else:
            mean = list(self.running_mean.data)
            var = list(self.running_var.data)

        return _BatchNorm1dFunction.apply(
            x,
            self.weight,
            self.bias,
            Tensor(mean, (features,), device=x.device),
            Tensor(var, (features,), device=x.device),
            self.eps,
            self.training,
        )

    def __repr__(self) -> str:
        return (
            f"BatchNorm1d({self.num_features}, "
            f"eps={self.eps}, momentum={self.momentum})"
        )


class LayerNorm(Module):
    """Layer Normalization over the last dimension.

    For each sample independently, computes:
        y = gamma * (x - mean) / sqrt(var + eps) + beta

    Where mean and var are computed over the feature dimension.

    Args:
        normalized_shape: Size of the feature dimension to normalize
        eps: Small constant for numerical stability. Default: 1e-5

    Unlike BatchNorm:
    - Statistics are per-sample (not per-batch)
    - No running statistics needed
    - Same behavior in training and evaluation
    - Preferred in transformers and NLP models

    Example:
        ln = LayerNorm(512)
        x = Tensor.randn(8, 512)  # 8 samples, 512 features
        y = ln(x)                 # normalized per-sample
    """

    def __init__(
        self,
        normalized_shape: int,
        eps: float = 1e-5,
    ) -> None:
        super().__init__()
        _validate_dimension(normalized_shape, "normalized_shape")
        eps = _validate_eps(eps)
        object.__setattr__(self, "normalized_shape", normalized_shape)
        object.__setattr__(self, "eps", eps)

        # Learnable affine parameters
        self.weight = Parameter(Tensor.ones(normalized_shape))  # gamma
        self.bias = Parameter(Tensor.zeros(normalized_shape))  # beta

    def forward(self, x: Tensor) -> Tensor:
        """Normalize each sample across its feature dimension.

        For 2-D input (batch, features):
            For each row i:
                mean_i = mean(x[i, :])
                var_i = var(x[i, :])
                y[i, j] = gamma[j] * (x[i,j] - mean_i) / sqrt(var_i + eps) + beta[j]
        """
        if x.ndim != 2:
            raise ValueError(f"LayerNorm expects 2-D input, got {x.ndim}-D")

        batch_size, features = x.shape
        if batch_size == 0:
            raise ValueError("LayerNorm does not accept an empty batch")
        if features != self.normalized_shape:
            raise ValueError(
                f"Expected {self.normalized_shape} features, got {features}"
            )
        return _LayerNormFunction.apply(x, self.weight, self.bias, self.eps)

    def __repr__(self) -> str:
        return f"LayerNorm({self.normalized_shape}, eps={self.eps})"
