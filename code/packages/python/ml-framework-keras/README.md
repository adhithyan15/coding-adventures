# ml-framework-keras

A Keras 3-compatible high-level neural network API built on top of `ml-framework-core`. Provides the famous "3-line training" experience: define a model, compile it, fit it.

## Where It Fits

This package sits at the top of the ML framework stack:

```
ml-framework-keras   ← YOU ARE HERE (highest-level API)
ml-framework-torch   ← PyTorch-style mid-level API
ml-framework-core    ← Shared tensor/autograd engine
blas-library         ← Linear algebra primitives
```

## Quick Start

```python
import ml_framework_keras as keras
from ml_framework_keras.layers import Dense, Dropout
from ml_framework_core import Tensor

# 1. Define the model
model = keras.Sequential([
    Dense(128, activation="relu"),
    Dropout(0.2),
    Dense(10, activation="softmax"),
])

# 2. Compile (connect optimizer, loss, metrics)
model.compile(
    optimizer="adam",
    loss="categorical_crossentropy",
    metrics=["accuracy"],
)

# 3. Train
history = model.fit(x_train, y_train, epochs=10, batch_size=32,
                    validation_data=(x_val, y_val))
```

### Trainable embeddings

`Embedding` accepts integer IDs with any tensor shape. It appends the vector
width to that shape, and repeated IDs accumulate their contributions into the
same table row during backpropagation.
Out-of-range exact integer IDs raise a bounded `IndexError`, including IDs too
large for Python decimal conversion; the existing integer digit guard stays enabled.

```python
from ml_framework_keras import Sequential
from ml_framework_keras.layers import Embedding
from ml_framework_core import Tensor

model = Sequential([Embedding(input_dim=4, output_dim=2)])
model.compile(optimizer="sgd", loss="mse")
history = model.fit(
    Tensor([2, 0, 2], shape=(1, 3)),
    Tensor([0.0] * 6, shape=(1, 3, 2)),
    epochs=1,
    batch_size=1,
    verbose=0,
)
```

The input has shape `(1, 3)`, so the model output has shape `(1, 3, 2)`.
The two uses of ID `2` both contribute to the update for embedding row `2`.

## Modules

### Layers (`keras.layers`)
- **Dense** — Fully connected layer with optional activation
- **Dropout** — Regularization by randomly zeroing activations
- **BatchNormalization** — Normalize across the batch dimension
- **LayerNormalization** — Normalize across features (used in transformers)
- **Flatten** — Collapse spatial dimensions into a flat vector
- **Embedding** — Map integer indices to dense vectors
- **Input** — Symbolic placeholder for the Functional API
- **ReLU, Softmax** — Standalone activation layers

### Models (`keras.Sequential`, `keras.Model`)
- **Sequential** — Linear stack of layers
- **Model** — Functional API for complex architectures

Both share: `compile()`, `fit()`, `evaluate()`, `predict()`, `summary()`

### Optimizers (`keras.optimizers`)
- **SGD** — Stochastic Gradient Descent with optional momentum
- **Adam** — Adaptive Moment Estimation (default choice)
- **RMSprop** — Root Mean Square Propagation
- **AdamW** — Adam with decoupled weight decay

### Losses (`keras.losses`)
- **MeanSquaredError** / `"mse"` — Regression
- **MeanAbsoluteError** / `"mae"` — Robust regression
- **BinaryCrossentropy** — Binary classification
- **CategoricalCrossentropy** — Multi-class (one-hot labels)
- **SparseCategoricalCrossentropy** — Multi-class (integer labels)

### Metrics (`keras.metrics`)
- **Accuracy** — General accuracy metric
- **BinaryAccuracy** — With configurable threshold
- **CategoricalAccuracy** — Argmax comparison
- **MeanSquaredError** / **MeanAbsoluteError** — Regression metrics

### Callbacks (`keras.callbacks`)
- **History** — Records training metrics (returned by `fit()`)
- **EarlyStopping** — Stop when metric plateaus
- **ModelCheckpoint** — Save best model weights
- **LearningRateScheduler** — Dynamic learning rate adjustment

### Activations (`keras.activations`)
- `relu`, `sigmoid`, `tanh`, `softmax`, `gelu`, `linear`
- String-based lookup: `get_activation("relu")`

### Backend (`keras.backend`)
- `get_backend()` / `set_backend()` — Backend selection

## String-Based Configuration

All components support string-based lookup for ergonomic model definition:

```python
model.compile(
    optimizer="adam",        # → Adam()
    loss="mse",              # → MeanSquaredError()
    metrics=["accuracy"],    # → [Accuracy()]
)
```

## Running Tests

```bash
bash BUILD
```

The Python BUILD expects its declared transitive source dependencies to be
materialized; the repository Go build tool manages the dependency graph.

## Bounded embedding model checks

With a separately built trusted Warrant compiler, run from this package:

```bash
node tools/validate_embedding_model.mjs /path/to/warrant-compiler/dist/index.js
node --experimental-test-coverage \
  --test-coverage-include='**/tools/embedding_model_contract.mjs' \
  tests/test_embedding_warrant.mjs /path/to/warrant-compiler/dist/index.js
```

Use the repository CI's pinned Node 22.23.5 for qualification. The runner pins
six example identities, one claim, seed 20261213 and 128 samples. Its independent
host routes upstream integer events into two row buckets. The all-zero faulty
host must fail the named selected-row, negative-upstream, repeated-contribution
and property oracles; unexpected errors cannot masquerade as those witnesses.
No JSON report is printed until correct-host and faulty-host admission finish.

The compiler path is explicit trusted development code. The pure admission
helper receives model text and compiler functions without acquiring host I/O.
The CLI reads the exact local model, imports the selected compiler and prints
its report. Development tests own temporary fixtures/processes and clean them
up; generated capability bindings, whole-dependency effect analysis and OS
confinement for that boundary remain incomplete. The production runtime gains
no grant through these tools.

This model checks bounded scalar contributions, separately from Python
Function behavior, shapes/index validation, ownership, optimizer training,
binary64, SAT/typechecking or class-wide CWE absence. Python source is unchanged
by this runner addition. Scoped helper coverage does not include CLI processes,
compiler dependencies or the whole package. NN64 adopts these checks in the
existing required model job with one locked compiler build and preserved Torch
validation. Exact consumed inputs select the model-only job, and the new
workflow guard runs through the required metadata portfolio catalogue. Local
qualification and protected CI outcomes remain separate evidence. The independent
model-job preflight uses an explicitly pinned Python3.12.16 setup; the guard
checks the named unconditional setup and its ordering, not just version text.
The admitted shared-job profile uses known plain action declarations and plain
Node model steps, bounded independent Python binding preflights, and the exact
normalization helper's single `NN60_WARRANT_COMPILER` environment shape. Other
environment keys/paths/encodings remain rejected. This is source grammar
compatibility, not execution of another model's helper. Quoted/flow/alias/merge
action encodings fail closed.
Python BUILD has no Node dependency.

### Local composed model CI

The reviewed local neural stack retains its Torch, Norm, NN58, NN59 and TF
checks while adding this package's seven-result embedding model and admission
suite. The Keras workflow observer admits only the two exact existing NN58
compiler environment shapes beside the canonical Norm helper. Other environment
keys, paths, headers and masked commands remain rejected; this is a bounded
text profile, not a general YAML/shell engine or a sandbox.

The actual merged Keras runtime tree, including the bounded huge-ID error fix,
is preserved separately from this abstract integer model. Current local model
checks do not establish Python source equivalence, SAT/typecheck/general CWE
absence, hosted CI success, model quality or hardware performance. Public
promotion and independent exact-head integration review remain separate gates.
