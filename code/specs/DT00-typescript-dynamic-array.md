# DT00 TypeScript dynamic array profile

## Scope

`@coding-adventures/dynamic-array` is a new mutable, growable contiguous-array
package. It does not replace or modify the immutable
`@coding-adventures/hash-map` wrapper around native `Map`.

## API and bounds

The class provides `length`, `len()`, `capacity`, checked `get` and `set`,
`append`, `pop`, `insert`, `remove`, `clear`, `toArray`, and iteration. Element
indexes are integers in `[0, length)`. Insert indexes are integers in
`[0, length]`. `pop` and `remove` on an empty or out-of-range position throw
`RangeError`.

`initialCapacity` defaults to zero. `maxCapacity` defaults to the JavaScript
array length limit and can be set lower for resource bounds. Both must be
non-negative safe integers; initial capacity cannot exceed the limit. Growth
doubles capacity, clamps at the limit, and checks the requested length before
mutating contents. Failed growth throws `RangeError` and preserves state.
`clear` removes elements while retaining capacity.

`[Symbol.iterator]()` snapshots the current elements at iterator acquisition.
Mutations after acquisition do not affect that iterator. `toArray()` also
returns a copy. The underlying storage is private.

## Verification boundary

The package tests compare every history of up to four operations from a finite
11-operation alphabet against a native-array model, replay seeded longer
histories and a byte-addressable corpus, and verify that a deliberately faulty
insert adapter is rejected. These checks establish only their stated finite
bounds; no SAT result or general proof is claimed.
