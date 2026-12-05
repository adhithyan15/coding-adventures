# coding_adventures_rope

Rope data structure with concat, split, indexing, and rebalance
helpers. Dart lane of `rope`, ported from
[`code/packages/rust/rope`](../../rust/rope).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'package:coding_adventures_rope/rope.dart';

void main() {
  final rope = concat(ropeFromString('hello'), ropeFromString(' world'));
  print(length(rope)); // 11
  print(ropeToString(split(rope, 5).$1)); // hello
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `RopeNode::{Leaf, Internal}` newtype | `LeafNode` / `InternalNode extends RopeNode` | flattened (same construction, equality, depth outcomes) |
| `len` / `is_empty` | `length` / `isEmpty` getters | Dart collection vocabulary |
| `index` / `substring` / `depth` / `is_balanced` methods | same names | methods, like the reference |
| free `length`/`index`/`substring`/`depth`/`is_balanced` | same names | delegate to members |
| free `to_string` | `ropeToString` | top-level `toString` would be a footgun; `Rope.toString` renders the text |
| `index` | `String?` (one scalar) | `char` has no Dart scalar; null past the end, like `Option` |
| `char` positions | rune positions | identical for valid text |
| clamps | same clamps | negatives clamp to 0 (split/substring), negative delete length deletes nothing: the `usize` domain cannot express them |

Equality is structural (same shape, chunks, weights, length), like
the derived `PartialEq`.

## Errors

The rope is total: every out-of-range position clamps, `index` past
the end returns null, and nothing throws.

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
