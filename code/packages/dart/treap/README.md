# coding_adventures_treap

A Dart port of the `treap` Rust crate: a treap (binary search
tree heap-ordered on random priorities) with order statistics.
All updates are persistent — they return new trees and never
change their inputs.

```dart
import 'package:coding_adventures_treap/treap.dart';

final treap = Treap<int>()
    .insert(8, 0.8)
    .insert(3, 0.7)
    .insert(10, 0.6);
treap.toSortedArray(); // [3, 8, 10]
treap.kthSmallest(2); // 8
```

Operations never fail: missing keys miss, duplicate inserts and
deletes of absent keys are no-ops, and out-of-range ranks return
null. [Treap.isValidTreap] checks BST order, heap order, and
every cached size.

Porting notes:

- The reference's `Ord` bound maps to [Comparable]: keys need a
  total order from their type, exactly as in Rust.
- Omitted priorities draw from a process-global xorshift stream
  that matches the reference bit-for-bit (isolates do not share
  the counter).
- Ownership becomes cloning and borrows become snapshots:
  updates clone their inputs, and [Treap.search], [Treap.root],
  and [treapSearch] return copies.
- `Debug` mirrors are byte-exact for integer keys, including
  normalized `double` spellings (`inf`, unsigned exponents).
  String keys render unquoted (Dart has no `Debug` bound).
- `Clone` derives have no Dart counterpart and are not mirrored.
