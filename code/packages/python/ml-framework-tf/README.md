# ml-framework-tf

A TensorFlow-compatible API built on top of `ml-framework-core`. This package
provides the familiar TensorFlow/Keras programming model while delegating all
tensor operations and automatic differentiation to the shared core engine.

## What This Package Provides

### TensorFlow Core API

```python
import ml_framework_tf as tf

# Constants (immutable) and Variables (mutable)
x = tf.constant([1.0, 2.0, 3.0])
w = tf.Variable([0.5, 0.5, 0.5], name="weights")

# GradientTape for explicit gradient tracking
with tf.GradientTape() as tape:
    y = w * x
    loss = tf.reduce_sum(y)
grads = tape.gradient(loss, [w])
# grads[0].data == [1.0, 2.0, 3.0]
```

### tf.nn — Activation Functions

```python
tf.nn.relu(x)        # max(0, x)
tf.nn.sigmoid(x)     # 1 / (1 + exp(-x))
tf.nn.softmax(x)     # probability distribution
tf.nn.gelu(x)        # transformer activation
```

### tf.math — Mathematical Operations

```python
tf.math.log(x)
tf.math.exp(x)
tf.math.sqrt(x)
tf.math.abs(x)
```

### tf.keras — High-Level Training API

```python
# Build a model
model = tf.keras.Sequential([
    tf.keras.layers.Dense(128, activation='relu', input_dim=784),
    tf.keras.layers.Dropout(0.3),
    tf.keras.layers.Dense(10, activation='softmax'),
])

# Compile with optimizer, loss, and metrics
model.compile(
    optimizer='adam',
    loss='sparse_categorical_crossentropy',
    metrics=['accuracy'],
)

# Train
history = model.fit(x_train, y_train, epochs=10, batch_size=32,
                    validation_data=(x_val, y_val))

# Evaluate and predict
loss, accuracy = model.evaluate(x_test, y_test)
predictions = model.predict(x_new)
```

### Trainable Embedding Lookup

`tf.keras.layers.Embedding` accepts a one-dimensional tensor of finite,
integral row indices. Repeated indices add their gradient contributions to the
same table row; the indices themselves are discrete and have no gradient.
For example, a tape and optimizer update can train only the selected rows:

```python
embed = tf.keras.layers.Embedding(input_dim=100, output_dim=8)
token_ids = tf.constant([5.0, 10.0, 5.0])

with tf.GradientTape() as tape:
    vectors = embed(token_ids)
    loss = tf.reduce_sum(vectors)

gradients = tape.gradient(loss, embed.trainable_weights)
tf.keras.optimizers.SGD(learning_rate=0.1).apply_gradients(
    zip(gradients, embed.trainable_weights)
)
```

The core `no_grad()` context still computes lookup values but does not attach
an autograd graph. Its tracking state is process-global and is not safe for
overlapping concurrent thread or async-task contexts.

### tf.data — Data Pipelines

```python
dataset = tf.data.Dataset.from_tensor_slices((x_train, y_train))
dataset = dataset.shuffle(1000).batch(32)

for x_batch, y_batch in dataset:
    # training step
    pass
```

## How It Fits in the Stack

```
ml-framework-tf  (this package — TensorFlow API)
        |
        v
ml-framework-core  (shared tensor + autograd engine)
        |
        v
   blas-library  (linear algebra: sgemm, saxpy, etc.)
```

The core engine handles:
- Tensor storage and operations
- Computation graph construction
- Backward pass (reverse-mode autodiff)

This package adds the TensorFlow-specific API on top:
- `tf.GradientTape` for explicit gradient tracking
- `tf.Variable` for mutable, named tensors
- `tf.keras` for the high-level compile/fit/evaluate workflow

## Key Differences from PyTorch API

| Feature              | TensorFlow (this)           | PyTorch (ml-framework-torch) |
|----------------------|-----------------------------|------------------------------|
| Gradient tracking    | Explicit (GradientTape)     | Implicit (requires_grad)     |
| Training loop        | model.fit()                 | Manual loop                  |
| Loss argument order  | (y_true, y_pred)            | (prediction, target)         |
| Axis naming          | axis= parameter             | dim= parameter               |
| Layer naming         | Dense(units=64)             | Linear(out_features=64)      |

## Package Structure

```
src/ml_framework_tf/
├── __init__.py        # tf.constant, tf.Variable, tf.zeros, etc.
├── variable.py        # Variable class
├── gradient_tape.py   # GradientTape
├── nn.py              # tf.nn activations
├── math_ops.py        # tf.math operations
├── random.py          # tf.random.normal
├── data.py            # tf.data.Dataset
└── keras/
    ├── layers.py      # Dense, Dropout, BatchNorm, Embedding, etc.
    ├── models.py      # Sequential, Model
    ├── optimizers.py   # SGD, Adam, RMSprop, AdamW
    ├── losses.py      # MSE, BCE, CCE, SCCE, MAE
    ├── metrics.py     # Accuracy, BinaryAccuracy, MSE, MAE
    ├── callbacks.py   # EarlyStopping, ModelCheckpoint, History
    └── activations.py # relu, sigmoid, softmax, tanh, gelu
```

## Development

```bash
# Run the package's TAP v14 suite (from this package directory)
PYTHONPATH="src:../test-bootstrap/src:../logic-gates/src:../arithmetic/src:../clock/src:../fp-arithmetic/src:../gpu-core/src:../parallel-execution-engine/src:../compute-unit/src:../cache/src:../device-simulator/src:../compute-runtime/src:../vendor-api-simulators/src:../blas-library/src:../ml-framework-core/src" python3 tests/run_tests.py

# Lint (from the repository root)
uvx --from ruff ruff check code/packages/python/ml-framework-tf/src code/packages/python/ml-framework-tf/tests
```

The package-local Warrant file is a scalar model oracle. Its manual
syntax/evaluation check is kept separate from the Python `BUILD` command and
does not bind or prove the Python implementation.


### Reproducible Warrant model check

After building the repository Warrant compiler, run from this package:

```bash
node tools/validate_warrant.mjs ../../typescript/warrant-compiler/dist/index.js
node --experimental-test-coverage --test-coverage-include='**/tools/tf_model_contract.mjs' tests/test_warrant_model.mjs ../../typescript/warrant-compiler/dist/index.js
```

The compiler argument is an explicit trusted module path; adjust it to your
actual build. The runner admits exactly six named examples and two named
claims with seed 20261212 and 128 samples per claim. It also executes
independent last-write scatter and wrong-row lookup hosts, requiring exactly
the specified semantic counterexamples. Missing checks, downgraded claims,
contradictory results and setup errors cannot count as successful evidence.
The source/evaluator helper is pure and receives the parser/evaluator as
arguments. The CLI alone reads the package model, imports the chosen trusted
compiler and writes its report. These development bindings are manual;
generated bindings, whole-dependency effect analysis and OS confinement are
not implemented. Neither importing a compiler nor injecting a callback is a
JavaScript sandbox.

Coverage above includes only the pure model-admission helper; it does not
cover the CLI or compiler dependency. Tests use invocation-owned temporary
fixtures and actual compiler execution. This is bounded integer model
evidence, not Python/Tensor/GradientTape source equivalence, tensor-shape or
ownership proof, binary64 verification, SAT or a general CWE absence claim.
Python BUILD remains Python-only. NN63 runs this validator and its complete
admission test file in the existing required model-check CI job, sharing one
locked compiler build with the unchanged Torch embedding validator. The job
selects the exact model/runner/helper/tests/specification inputs; ordinary TF
Python changes alone do not imply source-bound model verification. The
workflow contract suite is directly invoked in required metadata validation.
An independent metadata-consumer checker pins that route; the model job also
runs a stdlib-only TF preflight before compiler installation. Both checkers
pin the actual unconditional Python setup block (3.13.17), not unrelated
version strings. These bounded declaration checks do not prove arbitrary
workflow or shell semantics, or that local qualification used the hosted image.
Local qualification and protected GitHub CI outcomes remain separate evidence.

The shared model job admits an explicit small step syntax: its three known
action bodies and plain model runs, including other model preflights and the
exact compiler environment binding. Encoded keys, unknown actions, flow steps,
aliases and merges are rejected. This text profile adds a syntax boundary; it
does not interpret arbitrary YAML or prove arbitrary shell commands safe.

The profile also admits the exact NN60 normalization-helper step and its
`NN60_WARRANT_COMPILER` binding to this job's compiler. This is a composition
grammar check; the TF-only workflow does not execute that helper. Compiler
environment bindings are restricted to Node model steps, never Python
preflights, and additional keys or paths are rejected.
