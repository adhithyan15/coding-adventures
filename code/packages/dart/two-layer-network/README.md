# coding_adventures_two_layer_network

Pure Dart two-layer neural network primitives for hidden-layer examples (forward
pass, backpropagation gradients, and single-epoch parameter updates).

## Usage

```dart
import 'package:coding_adventures_two_layer_network/coding_adventures_two_layer_network.dart';

void main() {
  final inputs = [
    [0.0, 0.0],
    [0.0, 1.0],
    [1.0, 0.0],
    [1.0, 1.0],
  ];
  final pass = forward(inputs, xorWarmStartParameters());
  print(pass.predictions);
}
```

## Running the tests

```text
dart pub get --offline
dart format --output=none --set-exit-if-changed test
dart analyze --fatal-infos
dart run test/two_layer_network_test.dart
```
