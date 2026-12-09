# coding_adventures_vos_pool_contract

A Dart port of the `vos-pool-contract` Rust crate: the
fixed-id pool interface (VOS-C01c, VOS11). It owns the result
enums and the `Pool` interface that pool implementations
satisfy; it contains no pool implementation.

```dart
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';

class Example implements Pool<int> {
  @override
  int get b => 8;
  @override
  int init() => 0;
  @override
  (Alloc, int) alloc(int state) => (Alloc.empty, state);
  @override
  (Free, int) free(int state, int id) => (Free.unchanged, state);
}

final example = Example();
final state = example.init();
```

`Alloc.id` throws an `ArgumentError` outside the reference
`u8` range. The reference trait methods are static; Dart has
no abstract statics, so they are instance methods on the
interface.
