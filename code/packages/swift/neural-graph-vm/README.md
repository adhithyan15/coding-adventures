# NeuralGraphVM

## MatrixIR export

Build a scalar neural graph and export one F32 column per named binding
for a fixed batch. The caller chooses and invokes the executor.

```swift
import NeuralGraphVM
import NeuralNetwork

let model = createNeuralNetwork()
    .input("temperature")
    .weightedSum("scaled", inputs: [WeightedInput(from: "temperature", weight: 0.25)])
    .activation("normalized", input: "scaled", activation: "tanh")
    .output("result", input: "normalized", outputName: "score")

let exported = try exportNeuralGraphToMatrixIRJSON(model.graph, batchSize: 4)
```

Pass `exported.graphJSON` to a MatrixIR V1 JSON consumer. Fill the graph
inputs in `exported.inputNames` order and read output columns in
`exported.outputNames` order. The supported operations, limits, and F32
conversion rules are in the [Swift MatrixIR export spec](../../../specs/NN-swift-matrix-ir-export.md).

## Scalar reference

Scalar compiler and forward runner for Swift neural graphs.
