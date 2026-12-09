# coding_adventures_vos_pool_bitmap

A Dart port of the `vos-pool-bitmap` Rust crate: a fixed-id
pool in one byte. A set bit means its identifier is free;
allocation chooses and clears the lowest set bit.

```dart
import 'package:coding_adventures_vos_pool_bitmap/vos_pool_bitmap.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';

final pool = BitmapPool();
var state = pool.init();
final (result, next) = pool.alloc(state);
state = next;
```

The implementation is pinned to B = 8 by
`vos-pool-contract`. Operations are by-value and total. The
evidence-only ghost face (`Image`, `AbsW`, `CfgB`, and the
`vosGhost*` projections) ships as ordinary library API; in
the reference it sits behind a Cargo feature absent from
ordinary builds.
