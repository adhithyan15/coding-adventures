# ml-framework-torch

A PyTorch-compatible API layer built on top of `ml-framework-core`. This package provides the familiar PyTorch interfaces for building, training, and evaluating neural networks.

## Architecture

```
ml-framework-torch (this package)
    ├── nn.Module, nn.Linear, nn.ReLU, ...     (layers)
    ├── nn.MSELoss, nn.CrossEntropyLoss, ...   (loss functions)
    ├── optim.SGD, optim.Adam, ...             (optimizers)
    └── utils.data.DataLoader                  (data loading)
         │
         ▼
ml-framework-core
    ├── Tensor          (n-dimensional array)
    ├── Parameter       (learnable tensor)
    ├── Autograd        (backward / gradient computation)
    └── Functions       (differentiable ops: Add, MatMul, ReLU, ...)
```

`ml-framework-core` provides tensors, the autograd engine, and shared
differentiable operations. This package adds high-level layers and their
layer-specific forward and backward formulas.

## Quick Start

```python
import ml_framework_torch as torch

# Create tensors
x = torch.tensor([[1.0, 2.0], [3.0, 4.0]])
w = torch.randn(4, 2, requires_grad=True)

# Build a model
model = torch.nn.Sequential(
    torch.nn.Linear(2, 16),
    torch.nn.ReLU(),
    torch.nn.Linear(16, 1),
)

# Define loss and optimizer
loss_fn = torch.nn.MSELoss()
optimizer = torch.optim.Adam(model.parameters(), lr=0.01)

# Training loop
target = torch.tensor([[1.0], [0.0]])
for epoch in range(100):
    optimizer.zero_grad()
    output = model(x)
    loss = loss_fn(output, target)
    loss.backward()
    optimizer.step()
```

## Components

### nn.Module

Base class for all layers. Handles parameter registration, train/eval modes, and state serialization.

```python
class MyModel(torch.nn.Module):
    def __init__(self):
        super().__init__()
        self.fc1 = torch.nn.Linear(784, 128)
        self.relu = torch.nn.ReLU()
        self.fc2 = torch.nn.Linear(128, 10)

    def forward(self, x):
        return self.fc2(self.relu(self.fc1(x)))
```

### Layers

| Layer | Description |
|-------|-------------|
| `Linear(in, out)` | Fully connected: y = x @ W.T + b |
| `ReLU()` | max(0, x) |
| `GELU()` | Smooth ReLU used in transformers |
| `Sigmoid()` | Squash to (0, 1) |
| `Tanh()` | Squash to (-1, 1) |
| `Softmax(dim)` | Probability distribution |
| `LogSoftmax(dim)` | Numerically stable log-probabilities |
| `Dropout(p)` | Regularization by random zeroing |
| `BatchNorm1d(features)` | Batch normalization |
| `LayerNorm(features)` | Layer normalization |
| `Embedding(vocab, dim)` | Token embedding lookup |
| `Flatten()` | Reshape to 2-D |
| `Sequential(*layers)` | Chain layers in order |

### Normalization gradients

`BatchNorm1d(features)` accepts a non-empty `(batch, features)` tensor and uses
population variance over the batch while training. It updates `running_mean`
and `running_var` once per training forward using `momentum`; evaluation uses
those stored values and does not update them. `LayerNorm(features)` normalizes
each row independently and behaves the same in training and evaluation.

Both layers connect their inputs, `weight`, and `bias` to the shared autograd
engine. Backward accumulates affine gradients across rows. For LayerNorm, the
weight-scaled upstream gradient is formed before reducing over the feature
axis; applying a vector weight after those reductions gives incorrect input
gradients. A training-mode BatchNorm call inside `no_grad()` still updates its
running statistics while returning an output without an autograd edge.

Constructor options are normalized to binary64: epsilon must remain finite and
strictly positive after conversion, so overflow and underflow-to-zero are
rejected with `ValueError`. Momentum is checked against `[0, 1]` in its original
real domain before rounding. Representable `Fraction` values remain supported.

The scoped rules and limits are in
[NN60](../../../specs/NN60-torch-normalization-autograd.md). The current
`Module.state_dict()` contains registered parameters only; it is not a full
training-resume checkpoint and does not include BatchNorm's running buffers.
The separate `ml_framework_torch_normalization.warrant` file checks a bounded
exact-integer rationalized gradient model, including the nonuniform LayerNorm
fixture and reduction mutants. It is a mathematical model only: it does not
execute or prove this Python implementation.
Run it with a separately built Warrant compiler (ESM API) and Node 22:

```bash
node tools/check_normalization_models.mjs /path/to/warrant-compiler/dist/index.js
```

The runner admits exactly ten normalization examples and two claims, with fixed
128 samples per claim and seed `20261213`, then requires two unique in-memory
model edits to fail their named arithmetic examples. It rejects missing, renamed,
duplicate or converted checks and refuses panic/setup errors as mutant evidence.
Run `node tools/test_normalization_models.mjs /path/to/warrant-compiler/dist/index.js`
for its actual-CLI admission regressions. For measured pure-helper coverage, set
`NN60_WARRANT_COMPILER=/path/to/warrant-compiler/dist/index.js` and run
`node --test --experimental-test-coverage --test-coverage-include="**/normalization_model_contract.mjs" tools/test_normalization_contract.mjs`. Embedding is validated separately by
the hosted validator above; its merged seven checks and both host controls are
retained, and are never evaluated with normalization's empty host map. With the `PYTHONPATH` from `BUILD`, run
`python3 tools/check_normalization_negative_controls.py` to check that the public
Python regression oracles reject five in-memory source mutants. These tools do
not modify the package source or the compiler. See
[NORMALIZATION-ASSURANCE.md](NORMALIZATION-ASSURANCE.md) for the evidence scope
and remaining gaps.

### Training an Embedding

Embedding lookup keeps the selected row connected to its learnable table. If a
token appears more than once in a batch, its row receives the sum of those
positions' gradients. This small example starts with every table value at one;
the repeated token `2` receives twice the update of token `0`:

```python
from ml_framework_core import Tensor
from ml_framework_torch.nn import Embedding
from ml_framework_torch.optim import SGD

embedding = Embedding(4, 2)
embedding.weight.data = [1.0] * 8
optimizer = SGD([embedding.weight], lr=0.1)
tokens = Tensor.from_list([2.0, 0.0, 2.0])

optimizer.zero_grad()
loss = embedding(tokens).sum()
loss.backward()
print(embedding.weight.grad.data)
# [1.0, 1.0, 0.0, 0.0, 2.0, 2.0, 0.0, 0.0]
optimizer.step()
print(embedding.weight.data)
# [0.9, 0.9, 1.0, 1.0, 0.8, 0.8, 1.0, 1.0]
```

The shared `ml-framework-core` `Function.apply` path honors `no_grad()`;
its synchronous, process-global context semantics are specified in
[NN53](../../../specs/NN53-gradient-tracking-context.md).
The package Warrant now gives a bounded, one-coordinate integer model of lookup
and scatter-add in [NN54](../../../specs/NN54-torch-embedding-bounded-warrant.md).
Its local evaluator check is run explicitly with the TypeScript Warrant compiler:

```sh
npm --prefix code/packages/typescript/warrant-compiler ci --ignore-scripts
npm --prefix code/packages/typescript/warrant-compiler run build
node code/scripts/validate_torch_embedding_warrant.mjs
```

The check runs ground examples and seeded PROPERTY claims against an independent
host adapter, then checks that last-write-wins and wrong-row mutants are caught.
It does not run in this Python package's `BUILD` or CI today. It is abstract
integer evaluator evidence only: it does not prove Python source equivalence,
cover floating-point behavior, or replace the package's tensor and autograd
tests.

### Loss Functions

| Loss | Use Case |
|------|----------|
| `MSELoss()` | Regression |
| `L1Loss()` | Robust regression |
| `CrossEntropyLoss()` | Multi-class classification |
| `BCELoss()` | Binary classification (with sigmoid) |
| `BCEWithLogitsLoss()` | Binary classification (raw logits) |
| `NLLLoss()` | With LogSoftmax output |

### Optimizers

| Optimizer | Description |
|-----------|-------------|
| `SGD(params, lr, momentum)` | Stochastic Gradient Descent |
| `Adam(params, lr, betas)` | Adaptive Moment Estimation |
| `AdamW(params, lr, weight_decay)` | Adam with decoupled weight decay |
| `RMSprop(params, lr, alpha)` | Root Mean Square Propagation |

### Data Loading

```python
from ml_framework_torch.utils.data import TensorDataset, DataLoader

dataset = TensorDataset(features, labels)
loader = DataLoader(dataset, batch_size=32, shuffle=True)

for batch_x, batch_y in loader:
    # train on batch
    pass
```

## Functional API

Stateless versions of all operations:

```python
import ml_framework_torch.nn.functional as F

y = F.relu(x)
y = F.linear(x, weight, bias)
loss = F.cross_entropy(logits, labels)
loss = F.mse_loss(pred, target)
```

## Installation

```bash
pip install coding-adventures-ml-framework-torch
```

Requires `coding-adventures-ml-framework-core`.

## Testing

```bash
mise exec -- uv run pytest tests/ -v --cov=ml_framework_torch
```

Coverage target: 95%+

The normalization model's CI observer uses public repository job/step helpers
and a closed standard-library profile, including supported quoted scalar/key
forms. It adds no PyYAML tool dependency: central Python pin and monotone tool
policies remain enforced. Unsupported representations are profile refusals, not
whole-YAML equivalence or model/source/CWE proof.
