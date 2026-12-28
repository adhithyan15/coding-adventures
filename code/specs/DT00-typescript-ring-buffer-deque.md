# TypeScript ring-buffer deque

`@coding-adventures/ring-buffer-deque` provides a mutable generic deque backed
by its own circular array. `RingBufferDeque<T>` supports `pushFront`,
`pushBack`, `popFront`, `popBack`, `peekFront`, `peekBack`, `len`,
`isEmpty`, `clear`, and iteration. It does not wrap JavaScript's native array
for its state.

`popFront`, `popBack`, `peekFront`, and `peekBack` throw `RangeError` on an
empty deque. `clear` empties the deque while retaining its capacity. Iterators
are shallow snapshots taken when `[Symbol.iterator]()` is requested. Values of
`undefined` are ordinary elements: length tracks occupancy independently of
slot contents.

The optional constructor accepts `initialCapacity` and `maxCapacity`, both
nonnegative safe integers no greater than the native JavaScript array limit
(2^32 - 1). The initial capacity cannot exceed the maximum. Capacity starts at
zero by default and grows geometrically as needed, capped by `maxCapacity`.
An operation that would exceed the limit throws `RangeError` before changing
the deque. At zero capacity, first growth allocates one slot.

Endpoint pushes and pops take amortized O(1) time; peeks, `len`, and `isEmpty`
take O(1). Growth takes O(n) for that operation. `clear` takes O(n) to release
references to occupied values and retains allocated storage. Snapshot iteration
takes O(n) time and temporary space.
