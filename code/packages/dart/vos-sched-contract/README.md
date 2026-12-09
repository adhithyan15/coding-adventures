# coding_adventures_vos_sched_contract

A Dart port of the `vos-sched-contract` Rust crate: the
scheduler interface (VOS-010, spec VOS10). It owns the outcome
enums and the `Sched` interface every scheduler implements; it
contains no scheduler.

A scheduler remembers which threads are ready to run and, when
asked, chooses one of them. Every operation has the by-value
shape `op(State, In) -> (Out, State)`: total, errors as
values, never panics, new state returned instead of mutating
the old one.

```dart
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';

class Bitmap implements Sched<int> {
  @override
  int get n => 8;
  @override
  int init() => 0;
  @override
  (Upd, int) insert(int s, int t) {
    if (t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = 1 << t;
    if (s & bit != 0) {
      return (Upd.unchanged, s);
    }
    return (Upd.changed, s | bit);
  }
  @override
  (Upd, int) remove(int s, int t) {
    if (t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = 1 << t;
    if (s & bit == 0) {
      return (Upd.unchanged, s);
    }
    return (Upd.changed, s & ~bit);
  }
  @override
  (Pick, int) dispatch(int s) {
    if (s == 0) {
      return (Pick.idle, s);
    }
    final top = 7 - (8 - s.bitLength);
    return (Pick.run(top), s & ~(1 << top));
  }
}

final sched = Bitmap();
final empty = sched.init();
```

`Pick.run` throws an `ArgumentError` outside the reference
`u8` range. The reference trait methods are static; Dart has
no abstract statics, so they are instance methods on the
interface.
