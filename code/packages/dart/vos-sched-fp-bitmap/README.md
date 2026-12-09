# coding_adventures_vos_sched_fp_bitmap

A Dart port of the `vos-sched-fp-bitmap` Rust crate: a
fixed-priority scheduler in one byte. Bit `t` is set when
thread `t` is ready; `dispatch` finds the highest set bit and
clears it.

```dart
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_fp_bitmap/vos_sched_fp_bitmap.dart';

final sched = FpBitmap();
var state = sched.init();
final (changed, ready) = sched.insert(state, 6);
state = ready;
final (pick, next) = sched.dispatch(state);
```

Every operation is total: a thread id outside `0..8` is
answered `Upd.outOfRange` and the state is returned unchanged.
The evidence-only ghost face (`Image`, `AbsW`, `CfgN`, and
the `vosGhost*` projections) ships as ordinary library API;
in the reference it sits behind a Cargo feature absent from
ordinary builds.
