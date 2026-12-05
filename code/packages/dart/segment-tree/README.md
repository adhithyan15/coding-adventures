# coding_adventures_segment_tree

Generic segment tree with range queries and point updates. Dart lane
of `segment-tree`, ported from
[`code/packages/rust/segment-tree`](../../rust/segment-tree).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'package:coding_adventures_segment_tree/segment_tree.dart';

void main() {
  final tree = SegmentTree.sumInts([2, 1, 5, 3, 4]);
  print(tree.query(1, 3)); // 9
  tree.update(2, 7);
  print(tree.query(1, 3)); // 11
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `SegmentTree::new` | `SegmentTree(array, combine, identity)` | same 1-indexed `4n+4` layout |
| `sum_tree` | `sumInts` / `sumDoubles` | Dart has no `Add` bound; one factory per numeric type |
| `min_tree` / `max_tree` | `minInts` / `maxInts` | int-only, like the reference's `Ord` bound (floats do not qualify there either) |
| identities | same values | min-int `0x7FFFFFFFFFFFFFFF`, max-int min-int64, sums `0`/`0.0` |
| `len` / `is_empty` / `to_array` | `length` / `isEmpty` / `toArray` | same semantics |
| `assert!(left <= right)` | `ArgumentError('left must be <= right')` | always thrown, like the panic |
| `assert!(right < n)` / `assert!(index < n)` | `RangeError('right out of bounds')` / `RangeError('index out of bounds')` | always thrown |
| `usize` indices | `int` indices | negatives fail closed (`RangeError`): the `usize` domain cannot express them, so there is no reference behavior to match — found by the fuzzer, which caught a slot-zero corruption |

The `SegmentValue` trait has no Dart equivalent: its min/max
identities are baked into the `minInts`/`maxInts` factories, and the
generic constructor accepts any combiner with a caller-chosen
identity.

## Errors

Empty trees are total: `query` returns the identity for any range and
`update` is a no-op. Non-empty trees throw `ArgumentError` on
inverted ranges and `RangeError` on out-of-bounds (including
negative) indices, with the reference's exact messages.

## Development

```sh
dart pub get
dart format --set-exit-if-changed .
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage \
  --function-coverage --fail-under=95
```

Property tests live in `test/properties_test.dart` (in-lane `pbt`,
fixed seeds); the hostile-input campaign in `test/fuzz_test.dart`
(in-lane `fuzz`, fixed seed). Both are deterministic: same code, same
results, every run.
