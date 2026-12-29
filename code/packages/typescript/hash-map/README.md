# @coding-adventures/hash-map

This package exports two distinct collections:

- `HashMap<K, V>` is an immutable wrapper over JavaScript `Map`.
- `SeparateChainingHashTable<K, V>` is a mutable separate-chaining table with
  caller-supplied `hash(key)` and `equals(a, b)` functions.

For the table, hashes must be stable uint32 values while keys are resident, and
equal keys must have equal hashes. Equality must be an equivalence relation.
The table grows above a 0.75 load factor. Iterators snapshot insertion order at
creation; update retains a key's position, while delete and reinsert moves it
to the end. Use `has` to distinguish a missing key from a stored `undefined`.
Hash/equality callbacks cannot re-enter public table operations: an attempted
reentrant call throws before mutation, and the guard is restored if a callback
throws. See [DT18b](../../../specs/DT18b-typescript-separate-chaining-hash-table.md)
for the complete contract.

Run `npm run benchmark` for an opt-in native `Map` comparison. It checks a small
preflight and final results before reporting single-run local timing without a
portable performance claim.
