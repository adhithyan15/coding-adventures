# Native Go Neural Framework

NN41 independently implements NN37 dense training using the existing native
Go matrix package. It is not a binding or a teaching-only warm start. Layers
support different widths and linear, sigmoid, tanh and ReLU activations.

```go
model, err := neuralframework.Seeded(
    []int{2, 4, 1},
    []neuralframework.Activation{neuralframework.Tanh, neuralframework.Sigmoid}, 7,
)
// Check err before use. Inputs and targets are sample-by-feature matrices.
if err != nil { panic(err) }
losses, err := model.Fit(inputs, targets, 3000, 1)
```

`New`, `Seeded`, `Predict`, `Gradients`, `TrainStep`, and `Fit` construct,
inspect and train full networks. `Step`, `ToCheckpoint`, `FromCheckpoint`,
`ToJSON`, and `FromJSON` provide owned portable V1 state. Arrays never alias
model state; invalid updates commit neither parameters nor optimizer step.
`Fit` returns initial plus post-update losses, including one loss for zero
epochs. Networks require external synchronization for concurrent mutation.

JSON readers reject missing/unknown fields, null/boolean numeric cells,
malformed shapes and unsafe step counts. Text loading is bounded to 4 MiB;
the owned record API operates on already-allocated typed data. Checkpoints
contain data only, never executable code or paths. The deterministic uint32
LCG is for reproducibility, not cryptography.

From this module directory:

```sh
go test ./... -cover
go vet ./...
go build ./...
go run ./cmd/xor
python ../../../scripts/validate_neural_framework_go.py
```

`go run ./cmd/xor --resume` accepts only a checkpoint JSON document on stdin
and advances exactly one step. The receipt contains `checkpoint`,
`predictions`, `initial_loss`, and `final_loss`. This proves native training
and native portable reload/resume. NN49's separate conformance runner
`python code/scripts/validate_neural_framework_interchange.py` (repository root,
with Node/TypeScript dependencies, Cargo, Go and Ruby installed, plus
`--c-executable PATH` for the harness-built C peer) executes all thirty
directed exchanges among Go, Python, TypeScript, Rust, Ruby and C through step 3002.
Selected required CI must pass before recording conformance delivery.

Tests consume the shared paper/seed/XOR fixture and all 55 NN40/NN43 checkpoint
cases, central finite differences for every parameter/activation, ownership,
overflow and atomicity boundaries. The six NN43 numeric-null cases cover single,
mixed and later-layer coordinates. Library coverage target is at least 95%.
See [NN41](../../../specs/NN41-native-go-dense-framework.md) and the
[lesson](../../../learning/machine-learning/native-go-dense-framework.md).

## Single-channel Conv1D on the CPU

`Conv1DValid` returns the complete stride-one windows of one scalar kernel,
using its taps in authored order. `Conv1DValidBackward` takes an upstream
feature-map derivative and returns the input, shared tap, and bias gradients.

```go
input := []float64{1, 2, 4, 8}
kernel := []float64{3, -2}
features, err := neuralframework.Conv1DValid(input, kernel, 0.5)
if err != nil {
    return err
}
gradients, err := neuralframework.Conv1DValidBackward(input, kernel, []float64{2, -3, 5})
if err != nil {
    return err
}
fmt.Println(features, gradients.Input, gradients.Kernel, gradients.Bias)
// [-0.5 -1.5 -3.5] [6 -13 21 -10] [16 32] 4
```

The caller supplies activation, pooling, loss, and optimizer behavior. A
max-pooling caller can place its upstream value at the selected output
position and zero elsewhere. The returned slices own their data. The
[Go Conv1D adjoint spec](../../../specs/NN06-go-valid-conv1d-adjoints.md)
defines arithmetic order, input limits, and overflow behavior.
