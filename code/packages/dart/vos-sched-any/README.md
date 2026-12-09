# coding_adventures_vos_sched_any

A Dart port of the `vos-sched-any` Rust crate: the
most-general scheduler, for evidence only. `dispatch`
proposes the oracle's thread, validates it, defaults to
`Idle` otherwise, and clears the bit when a thread runs.

```dart
import 'package:coding_adventures_vos_sched_any/vos_sched_any.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';

final sched = AnySched();
var state = sched.init();
final (changed, ready) = sched.insert(state, 6);
state = ready;
final (pick, next) = sched.dispatch(state);
```

It is sound (only permitted answers) and covering (every
permitted answer occurs for some oracle value) — and not a
scheduler to boot. The evidence-only ghost face (`Image`,
`AbsW`, `CfgN`, and the `vosGhost*` projections) ships as
ordinary library API; in the reference it sits behind a Cargo
feature absent from ordinary builds.
