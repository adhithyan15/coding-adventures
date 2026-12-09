# coding_adventures_manchester_baby_simulator

A Dart port of the `manchester-baby-simulator` Rust crate: a
functional simulator for the Manchester Baby (SSEM).

The machine is a 32-word store, a 32-bit accumulator, and a
five-bit counter that increments before each fetch. The port
runs single steps with debugger traces as well as bounded
runs to STP, masking every 32-bit operation explicitly to
match the reference wrapping.

```dart
import 'package:coding_adventures_manchester_baby_simulator/manchester_baby_simulator.dart';

final simulator = BabySimulator();
final result = simulator.execute(program, 1000);
final accumulator = result.finalState.accumulator;
```

Bound failures throw a `BabyError`.
