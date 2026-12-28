# DT18b TypeScript separate-chaining hash table

## Scope

`@coding-adventures/hash-map` keeps its existing immutable `HashMap` contract.
This document specifies the additive mutable `SeparateChainingHashTable<K, V>`
export. The immutable wrapper and `HashSet` that depends on it are unchanged.

## Key contract

Construction requires both `hash(key): number` and `equals(a, b): boolean`.
`hash` must return an integer in the inclusive range 0 through 4,294,967,295
(a uint32); other results throw `RangeError`. `equals` must return a boolean and be an equivalence relation. In particular,
if `equals(a, b)` is true, `hash(a)` and `hash(b)` must be equal. Both callbacks
must be deterministic and stable for as long as a key is resident. Mutating
state used by either callback while a key is resident is unsupported. The table
enforces callback non-reentrancy, but cannot enforce callback stability or
equality/hash congruence.

There is deliberately no implicit JavaScript hash policy. A caller selecting
SameValueZero equality must map `NaN` to one hash and `+0` and `-0` to the same
hash. Symbols and objects can use identity equality and stable identity hashes;
structural equality for objects requires a structural, stable hash. The key
contract applies equally to primitives, symbols, functions, and objects.

## Operations and ordering

Buckets contain collision chains. Lookup examines only the selected chain and
uses `equals` to identify a key. Inserting an equal key replaces its value
without changing its originally stored key or insertion position. A new key is
appended to its chain and to global insertion order. Deletion removes that key
from both. Deleting then inserting an equal key gives it a new, last position.

The initial bucket capacity defaults to 8 and must be an integer from 1 through
1,048,576.
The maximum load factor is 0.75. Before adding a new key that would exceed this
factor, the bucket count doubles (repeatedly if needed) and all resident entries
are re-bucketed. Capacity overflow throws `RangeError` before mutation. Delete
and clear do not shrink capacity; clear preserves it. Capacity overflow throws
`RangeError` before changing table contents. Size is the number of resident
keys. Deletion removes a chain node and its insertion-order record; finding the
order record is O(n).

`get` returns `undefined` for both absence and a stored undefined value; use
`has` to distinguish those cases. `set`, `delete`, and `clear` mutate and return
the table. Deleting an absent key has no effect. `entries()` returns a fresh
array of fresh `[key, value]` pairs in insertion order. `keys()` and `values()`
return fresh arrays in the same order. `keysIterator()`, `valuesIterator()`,
`entriesIterator()`, and the default iterator snapshot the sequence at iterator
creation; later table mutations do not affect that iterator. Returned pairs,
arrays, and iterators do not expose bucket nodes or internal storage.

## Callback reentrancy and assurance

Hash callbacks are validated at runtime for uint32 output. Equality/hash
congruence and callback stability are caller obligations, not proven properties.
While either callback is running, every public method and getter rejects
reentrant calls with `Error` before mutation. The guard is restored in a
`finally` path if the callback throws. An adapter may catch the rejection; its
attempted nested operation still does not run.

The package's opt-in benchmark compares a fixed insert/lookup/delete workload
with native `Map`. It verifies a small oracle preflight and each final result
before reporting single-run descriptive timings. This is not a performance
claim. No SAT or global correctness proof is claimed. Separate open-addressing
and tombstone behavior is outside this contract.

## Open-addressing sibling contract

`OpenAddressingHashTable<K, V>` is an additive sibling in the same package. It
uses the same caller-supplied `HashFunction` and `KeyEquality` contract above:
hashes are uint32 values, equality must return a boolean, equal keys must hash
equally, and both callbacks must stay deterministic while keys are resident.
The constructor signature is `(hash, equals, capacity = 8)`. Capacity must be a
safe integer from 1 through 1,048,576. Invalid capacity throws `RangeError`
before a table is created. Invalid hash output throws `RangeError`; a
non-boolean equality result throws `TypeError`. Callback exceptions propagate.
No mutation occurs unless all callbacks needed by that operation have completed
successfully. While either callback is running, every public table operation,
including reads and property getters, throws the exported
`ReentrantHashTableOperationError`. If that error escapes the callback, the
outer operation also throws and leaves the table unchanged. A callback may catch
the error; the attempted nested operation still has no effect, and the outer
operation proceeds according to the callback result. Callbacks must use their
own captured data rather than call back into the table.

The table uses linear probing: for hash `h` and capacity `m`, inspect
`h % m`, then `(h % m + 1) % m`, continuing with wraparound for at most `m`
slots. Slots are empty, occupied, or tombstones. Lookup stops at an empty slot,
continues across tombstones, and compares occupied keys only when their cached
hash matches. Insertion remembers the first tombstone but continues until it
finds an equal key or an empty slot; this prevents duplicate keys after a
tombstone. Equal-key `set` replaces only the value and retains the stored key
and insertion position. Deleting a key makes its slot a tombstone and removes
it from insertion order; inserting it again appends it at the end.

The maximum live load is 0.70. Before inserting a distinct key, if adding it
would exceed that live load, capacity doubles (clamping the final growth to the
maximum) until the load fits. Capacity never exceeds 1,048,576; if the next
insertion cannot fit within that limit, `set` throws `RangeError` without
changing the table. Rebuilds use cached uint32 hashes, preserve insertion
order, clear tombstones, and publish the new slot array only after it is fully
built. Tombstones are compacted in place by rehashing live entries when
tombstones are at least one quarter of capacity and exceed the live-entry
count. Deletion and `clear` do not shrink capacity; `clear` removes all entries
and tombstones while retaining capacity.

`size`, `capacity`, `has`, `get`, `set`, `delete`, and `clear` match the sibling
API. `get` returns `undefined` for absence or a stored undefined value, so `has`
distinguishes them. `set` and `clear` return the table; `delete` returns whether
a key existed. `entries()`, `keys()`, and `values()` return fresh arrays in
insertion order, and all iterators including the default iterator snapshot that
order at iterator creation. Arrays, pairs, and iterators do not expose slots or
internal storage.

This is an implementation contract, not a proof of equality/hash laws or
callback stability. Tests compare operation histories to an independent
ordered reference model, exercise forced collisions and wraparound, and replay
seeded fuzz histories. No SAT or global correctness claim is made.
