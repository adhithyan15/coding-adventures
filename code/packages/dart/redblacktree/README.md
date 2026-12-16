# coding_adventures_redblacktree (Dart)

Persistent left-leaning red-black tree with order statistics.
The Dart lane of the Rust `red-black-tree` crate: inserts and
deletes return new trees (the receiver is never mutated), with
predecessor / successor / kth-smallest queries and a validity
checker.

```dart
import 'package:coding_adventures_redblacktree/redblacktree.dart';

final tree = RBTree<int>.empty().insert(8).insert(3).insert(10);
print(tree.toSortedArray()); // [3, 8, 10]
print(tree.kthSmallest(2)); // 8
```

## API

- [RBTree] is the persistent ordered set; values must be
  [Comparable] (mirroring the source's `Ord` bound).
- [RBNode] is the node type; the free functions ([rbInsert],
  [rbDelete], [rotateLeft], [rotateRight], [blackHeight],
  [isValidRb], …) mirror the source's public helpers and mutate
  their argument in place, like the source's by-value ownership.
- Shapes, colors, subtree sizes, and query results are identical
  to the source for every operation sequence.
