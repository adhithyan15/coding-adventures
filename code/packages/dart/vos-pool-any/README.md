# coding_adventures_vos_pool_any

A Dart port of the `vos-pool-any` Rust crate: every safe pool
allocation choice, for evidence only. The state is a free-id
bitmap plus a private full-byte oracle register; allocation
uses the oracle when it names a free id, otherwise it falls
back to the lowest free id.

```dart
import 'package:coding_adventures_vos_pool_any/vos_pool_any.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';

final pool = AnyPool();
var state = pool.init();
final (result, next) = pool.alloc(state);
state = next;
```

Both operations preserve the raw register. The evidence-only
ghost face (`Image`, `AbsW`, `CfgB`, and the `vosGhost*`
projections) ships as ordinary library API; in the reference
it sits behind a Cargo feature absent from ordinary builds.
