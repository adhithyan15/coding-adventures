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
`has` to distinguish those cases. `set` and `clear` mutate and return the table.
`delete(key)` mutates and returns a boolean: `true` when a resident key was
removed, `false` when the key was absent. Deleting an absent key has no effect. `entries()` returns a fresh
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
