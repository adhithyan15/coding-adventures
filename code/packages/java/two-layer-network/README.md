# two-layer-network (Java)

Zero-dependency Java 21 implementation of a two-layer feedforward neural network (`TwoLayerNetwork`) supporting `LINEAR` and `SIGMOID` activations, forward passes exposing hidden activations, and single-epoch gradient-descent training (`trainOneEpoch`).

## Usage

```java
var pass = TwoLayerNetwork.forward(inputs, TwoLayerNetwork.xorWarmStartParameters());
var step = TwoLayerNetwork.trainOneEpoch(inputs, targets, TwoLayerNetwork.xorWarmStartParameters(), 0.5);
```

## Testing

```bash
gradle --no-daemon --no-build-cache --max-workers=1 test check
```
