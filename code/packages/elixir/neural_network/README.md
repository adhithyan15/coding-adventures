# neural_network

Graph-native neural network primitives for Elixir.

`NeuralNetwork.CausalConv1D` trains a two-tap causal temporal layer on the
CPU. Each prediction uses the current sample and one delayed sample, with a
Tanh activation. The immutable step returns a new model and the pre-update
loss and gradients.

```elixir
alias NeuralNetwork.CausalConv1D
alias NeuralNetwork.CausalConv1D.Parameters

model = %Parameters{delayed_weight: 0.1, current_weight: 0.2, bias: 0.0, dilation: 2}
signal = [1.0, 0.0, -1.0, 0.5]
target = [0.0, 0.0, 0.5, 0.0]
{:ok, next, %CausalConv1D.Gradient{loss: loss}} = CausalConv1D.step(model, signal, target, 0.05)
{:ok, prediction} = CausalConv1D.predict(next, signal)
```

Pass a module implementing `CausalConv1D.GradientProvider` as the fifth
argument to supply a gradient. The [training specification](../../../specs/NN06-elixir-causal-conv1d-training.md)
defines the value ranges, gradient order and failure returns.
