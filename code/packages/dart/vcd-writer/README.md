# coding_adventures_vcd_writer

A Dart port of the `vcd-writer` Rust crate: a streaming text
writer for the VCD format defined in IEEE 1364-2005 §18. VCD
files are read by GTKWave, Surfer, ModelSim, and every other
waveform viewer.

The writer is decoupled from any specific simulator: callers
feed it time-stamped value changes, and an `attach` helper
routes hardware-vm-style events to it.

```dart
import 'package:coding_adventures_vcd_writer/vcd_writer.dart';

final vcd = VcdWriter('1ps');
vcd.openScope('adder');
final aId = vcd.declare('a', 4, 'wire');
final sumId = vcd.declare('sum', 5, 'wire');
vcd.closeScope();
vcd.endDefinitions();

vcd.time(0);
vcd.valueChange(aId, 0);
vcd.valueChange(sumId, 0);

vcd.time(10);
vcd.valueChange(aId, 3);
vcd.valueChange(sumId, 8);

final text = vcd.finish();
```

Simulation times above 2^63 - 1 and widths above 2^32 - 1
throw an `ArgumentError`: they are unrepresentable in a Dart
integer against the reference `u64`/`u32` ranges. Absurd
widths mask the shift amount modulo 64 exactly like the
reference release build. `dumpInitial` emits in declaration
order; the reference iterates an unordered map, so
multi-signal dump order is unspecified on both sides.
