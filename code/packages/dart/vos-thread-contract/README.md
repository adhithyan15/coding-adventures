# coding_adventures_vos_thread_contract

A Dart port of the `vos-thread-contract` Rust crate: the
reduced thread-table interface (VOS-C02c, VOS12). It owns the
descriptors, replies, run targets, and the `ThreadTable`
interface that implementations satisfy; it contains no
thread-table implementation.

```dart
import 'package:coding_adventures_vos_thread_contract/vos_thread_contract.dart';

class Example implements ThreadTable<(int, int)> {
  @override
  int get t => 2;
  @override
  (int, int) init(Config config) => (0, 0);
  @override
  (Reply, (int, int)) create((int, int) state, int id) =>
      (Reply.invalidTransition, state);
  @override
  (Reply, (int, int)) exit((int, int) state, int id) =>
      (Reply.invalidTransition, state);
  @override
  (Reply, (int, int)) block((int, int) state, int id) =>
      (Reply.invalidTransition, state);
  @override
  (Reply, (int, int)) unblock((int, int) state, int id) =>
      (Reply.invalidTransition, state);
  @override
  (Reply, (int, int)) run((int, int) state, RunTarget target) =>
      (Reply.unchanged, state);
}

const config = Config(high0: false, tag0: false, tag1: true);
final state = Example().init(config);
```

Payload factories (`Reply.created`, `RunTarget.slot`) throw
an `ArgumentError` outside the reference `u8` range. The
reference trait methods are static; Dart has no abstract
statics, so they are instance methods on the interface.
