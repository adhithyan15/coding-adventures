# CodingAdventures.TwoLayerNetwork.CSharp

Two-layer neural network primitives for hidden-layer teaching examples (forward pass, backpropagation gradients, and multi-epoch training).

## Usage

```csharp
using CodingAdventures.TwoLayerNetwork;

var network = new TwoLayerNetwork(TwoLayerNetwork.XorWarmStartParameters(), learningRate: 0.5);
var predictions = network.Predict([[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]]);
```

## Development

```bash
bash BUILD
```
