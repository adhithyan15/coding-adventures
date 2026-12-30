# neural-graph-vm

Reference Go compiler and scalar forward interpreter for NN00 neural graph
bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.

## Scalar CPU training

The [Go CPU profile](../../../specs/NN58-go-cpu-profile.md) trains a graph
with one input `x`, the constant `one`, an `affine` weighted sum, and one
output `y`. The two incoming weights are trainable and have distinct
`nn.param` IDs. The constant edge learns the bias.

```go
graph := neuralnetwork.CreateNeuralNetwork("affine-demo").
    Input("x").
    Constant("one", 1, nil).
    WeightedSum("affine", []neuralnetwork.WeightedInput{
        {From: "x", Weight: 0.75, Properties: neuralnetwork.PropertyBag{"nn.trainable": true, "nn.param": "weight"}},
        {From: "one", Weight: -0.5, Properties: neuralnetwork.PropertyBag{"nn.trainable": true, "nn.param": "bias"}},
    }, nil).
    Output("y", "affine", "y", nil, "").Graph

module, err := neuralgraphvm.CompileScalarTraining(graph)
if err != nil { return err }
state, err := neuralgraphvm.StartScalarTraining(module, neuralgraphvm.ScalarTrainingConfig{
    LearningRate: 0.125, SequenceID: "demo",
})
if err != nil { return err }
next, result, err := neuralgraphvm.RunScalarTrainingStep(module, state, neuralgraphvm.ScalarTrainingSample{
    X: 2, Target: -0.25, SequenceID: "demo", Index: 0,
})
if err != nil { return err }
fmt.Println(result.Loss, next.Parameters())
```

Use `RunScalarTrainingForward` for inference from trained state, and
`SerializeScalarTrainingState` and `RestoreScalarTrainingState` to save and
resume with the same compiled graph. The calling program supplies the bytes
and owns the sample ordering. The Go-local checkpoint contains binary64
parameters, the learning rate, and the cursor. The VM's model identity and
step outputs match the committed Python CPU reference fixture.
