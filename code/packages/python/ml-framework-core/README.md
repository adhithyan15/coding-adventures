# ML Framework Core

Shared tensor/autograd engine for PyTorch, TensorFlow, and Keras API layers.
Layer 2 of the accelerator computing stack.

## What This Does

This package provides the **shared computational engine** that all three ML
framework APIs (PyTorch, TensorFlow, Keras) build on:

- **Tensor**: n-dimensional array with automatic differentiation
- **Autograd**: computation graph and `backward()` algorithm (backpropagation)
- **Parameter**: learnable weight tensor (always tracks gradients)
- **Functions**: 20+ differentiable operations (add, matmul, relu, softmax, etc.)
- **DeviceManager**: maps device strings ("cpu", "cuda", "metal") to BLAS backends

## Quick Start

```python
from ml_framework_core import Tensor, Parameter

# Create tensors with gradient tracking
x = Tensor.from_list([[1.0, 2.0], [3.0, 4.0]], requires_grad=True)
w = Parameter(Tensor.randn(2, 2))

# Forward pass (builds computation graph)
y = x @ w
loss = y.sum()

# Backward pass (computes all gradients via chain rule)
loss.backward()

# Gradients are now available
print(w.grad)  # ∂loss/∂w
```

Use `no_grad()` to compute operation values without building an autograd graph.
The input leaves keep their explicit gradient flags, and tensor factories still
honor an explicit `requires_grad=True` argument:

```python
from ml_framework_core import Tensor, is_grad_enabled, no_grad

x = Tensor.from_list([2.0], requires_grad=True)
with no_grad():
    y = x * 3.0
    print(y.data, y.requires_grad, y.grad_fn)  # [6.0], False, None
    assert not is_grad_enabled()
assert is_grad_enabled()
assert x.requires_grad  # the context did not change the input leaf
```

Contexts nest synchronously and restore their state when a scope exits or
raises. The context state is process-global rather than thread- or task-local;
overlapping use from concurrent threads or async tasks is outside this
contract. `NN53` specifies the boundary behavior and tests alias-returning
custom Functions so detaching an output cannot alter an input leaf. Its
package-local Warrant covers only the two-input graph-attachment truth table;
it does not bind or prove the Python implementation.

## Rust acceleration

Large operations can run in Rust through the optional
`coding_adventures_matrix_rust_python` extension (MX10). Which backend runs is
decided by an accelerator object, not by a global flag:

```python
from ml_framework_core import MatMulFunction, RustAccel, Tensor

a = Tensor([1.0, 2.0, 3.0, 4.0], (2, 2), requires_grad=True)

a @ a                                               # DEFAULT_ACCEL
MatMulFunction.apply(a, a, accel=RustAccel(None))   # force pure Python
```

- `DEFAULT_ACCEL` is built once at import: `RustAccel(extension)` if the
  extension loads, `RustAccel(None)` otherwise. Operators always use it.
- `Function.apply(..., accel=...)` chooses another. Backward uses the same
  accelerator as forward.
- `RustAccel(extension, matmul_threshold=..., elementwise_threshold=...)` is
  frozen. Below a threshold the work stays in Python. Rust computes in f32.

Tests inject a fake extension or `RustAccel(None)`. Parity tests against the
real extension are reported as skipped when it is not installed; CI does not
currently build it. `scripts/benchmark_mx10.py` compares the two paths.

## Architecture

```
PyTorch API  ──┐
TensorFlow API ├──→  ML Framework Core  ──→  BLAS Library  ──→  GPU Stack
Keras API     ──┘       (this package)        (Layer 3)       (Layers 4-11)
```

## Dependencies

- `blas-library` (Layer 3) — all tensor math dispatches here
