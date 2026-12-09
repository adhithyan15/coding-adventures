# coding_adventures_vos_sched_rr

A Dart port of the `vos-sched-rr` Rust crate: a round-robin
scheduler in two bytes. `dispatch` scans from the rotation
pointer, picks the first ready thread, clears its bit, and
moves the pointer one past it.

```dart
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_rr/vos_sched_rr.dart';

final sched = RoundRobin();
var state = sched.init();
final (changed, ready) = sched.insert(state, 6);
state = ready;
final (pick, next) = sched.dispatch(state);
```

Every operation is total: an out-of-range thread id answers
`Upd.outOfRange`, an empty mask answers `Pick.idle`, and a
pointer outside `0..8` is reduced `& 7` before use. The
evidence-only ghost face (`Image`, `AbsW`, `CfgN`, and the
`vosGhost*` projections) ships as ordinary library API; in
the reference it sits behind a Cargo feature absent from
ordinary builds.
