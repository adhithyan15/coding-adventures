# DT00 TypeScript linked-list profile

## Scope

`@coding-adventures/linked-list` provides mutable `SinglyLinkedList<T>` and
`DoublyLinkedList<T>` implementations behind the same `LinkedList<T>` API. It
is independent of `immutable-list-native`, `cas-list-operations`, and the
specialized network stack. Each list owns private node links and exposes
values, never nodes.

## API and bounds

Both implementations provide `length`, `len()`, `get`, `set`, `prepend`,
`append`, indexed `insert`, indexed `remove`, `popFront`, `popBack`, `clear`,
and iteration. `get`, `set`, and `remove` require integer indexes in
`[0, length)`. `insert` accepts integer indexes in `[0, length]`. Invalid
indexes and either pop operation on an empty list throw `RangeError` before
changing state.

Iterators take a shallow snapshot of the list's current values when
`[Symbol.iterator]()` is called. Subsequent structural changes or node-value
updates do not alter an acquired iterator; referenced objects are not deep-cloned. `clear`
drops head and tail references in O(1); nodes are reclaimed by the JavaScript
runtime when no snapshots or other references retain their values.

## Complexity

Both variants prepend and append in O(1) using head/tail links. Singly linked
`get` and `set` at index `i` cost O(i + 1); its interior indexed `insert` and
non-head `remove` also walk from the head in O(i + 1). Singly `popBack` walks
for the predecessor in O(n). Doubly linked indexed operations start from the
nearer endpoint in O(min(i, n - 1 - i) + 1); its `popBack` is O(1). Endpoint
insertion is O(1) for both. Snapshot iteration costs O(n) time and O(n)
temporary space for both.

## Opt-in benchmark

The repository `npm run benchmark` command is opt-in and is not part of package
`BUILD` or runtime dependencies. It checks both linked lists against a
native-array oracle before timing and compares front insertion plus middle
insert/remove operations with `DynamicArray` and native arrays. It verifies
final contents after timing and reports one local descriptive sample without
thresholds or portable performance claims.

## Verification boundary

The independent native-array model exhausts histories through length four over
a finite 14-action alphabet for both implementations. Separate seeded and
byte-addressable histories cover longer sequences. A faulty append adapter is
rejected by the same model check. These are bounded checks, not a general proof
or SAT result.
