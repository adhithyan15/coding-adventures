# @coding-adventures/hash-map

This package exports three collection APIs:

- `HashMap<K, V>` is an immutable wrapper over JavaScript `Map`.
- `SeparateChainingHashTable<K, V>` is a mutable separate-chaining table with
  caller-supplied `hash(key)` and `equals(a, b)` functions.
- `OpenAddressingHashTable<K, V>` is a mutable linear-probing table with
  tombstones and compaction.

Both mutable tables require caller-supplied `hash(key)` and `equals(a, b)`.
Hashes must be stable uint32 values while keys are resident, and equal keys
must have equal hashes. Equality must be an equivalence relation. The
separate-chaining table grows above a 0.75 load factor; the open-addressing
table grows above a 0.70 live load and compacts tombstones. The open-addressing
table rejects operations called from its callbacks with
`ReentrantHashTableOperationError`. Iterators snapshot insertion order at
creation; update retains a key's position, while delete and reinsert moves it
to the end. Use `has` to distinguish absence from a stored `undefined`.
See [DT18b](../../../specs/DT18b-typescript-separate-chaining-hash-table.md)
for both table contracts.

Run `npm run benchmark` for an opt-in native `Map` comparison. It checks a small
preflight and final results before reporting single-run local timing without a
portable performance claim.
