# Concurrent Go hash-map variants

This opt-in Go 1.26 module wraps the separate-chaining and open-addressing
hash maps with independent `sync.RWMutex` locks. Importing this one module
brings both backend dependencies and the transitive DT17 hash-functions
module. The existing concurrent built-in-map adapter remains separate.

Use `NewConcurrentSeparateChainingHashMap[V]()` or
`NewConcurrentOpenAddressingHashMap[V]()`; both also have a
`...WithCapacity[V](capacity)` checked constructor. The chaining `Set`
returns nothing. OA `Set` returns an error and preserves backend error
behavior, including `ErrNilMap` for a nil wrapper. A nil chaining Set/Clear
panics; a nil OA Clear is a no-op. Capacity/LoadFactor are available on both;
OA additionally exposes Tombstones.

Every map operation takes a read or write lock. Keys, Entries, Clone and
Iterator capture detached key bytes with shallow generic values. Iterator
captures a sorted snapshot under the read lock; Next runs after that lock
is released. A single cursor's Next is not synchronized across callers.
Callers must synchronize referenced V values and mutation of key input
slices during an operation. Do not copy a wrapper value after first use;
Clone gives independent map storage and lock ownership.

`./BUILD` runs vet, race-tested suites, build and a bounded replayable fuzz
lane. The [verification receipt](../../../specs/DS-HASH-MAP-GO-CONCURRENT-VARIANTS-VERIFICATION.md)
states the finite model and consumer evidence. It makes no speed or cache
claim.
