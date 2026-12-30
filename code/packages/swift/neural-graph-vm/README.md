# NeuralGraphVM

Scalar compiler and forward runner for Swift neural graphs.

```swift
import NeuralGraphVM
import NeuralNetwork

let model = try compileNeuralNetworkToBytecode(createXorNetwork())
let prediction = try runNeuralBytecodeForward(model, inputs: ["x0": 0, "x1": 1])
```

If a required input or register is absent, execution throws
`NeuralGraphVMError.missingValue`. A repeated bytecode edge ID throws
`NeuralGraphVMError.duplicateEdge`. Supply complete inputs to retry inference
with the same compiled module.
