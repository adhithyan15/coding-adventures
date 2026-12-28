# Concurrent Go hash-map variant wrappers

One opt-in Go 1.26 module, `concurrent-hash-map-variants`, exports
`ConcurrentSeparateChainingHashMap[V]` and
`ConcurrentOpenAddressingHashMap[V]`. This is the smallest publishable
wrapper root for both backends; importing it brings both separate-chaining
and open-addressing dependencies (and DT17 hash functions). Independent
module roots can be a later packaging decision if consumers need them.
The existing map, chaining, OA and concurrent-adapter modules are unchanged.

The constructors are `NewConcurrentSeparateChainingHashMap[V]`,
`NewConcurrentSeparateChainingHashMapWithCapacity[V]`,
`NewConcurrentOpenAddressingHashMap[V]`, and
`NewConcurrentOpenAddressingHashMapWithCapacity[V]`. Each capacity
constructor returns its backend's checked-capacity error unchanged.
The chaining wrapper retains `Set(key, value)` with no return value and nil
receiver Set/Clear panics. The OA wrapper retains
`Set(key, value) error`, propagating backend errors including ErrTableFull
when a distinct insert cannot fit. On a nil OA wrapper, Set checks the
pointer before locking and returns the backend's ErrNilMap; Clear is a
nil-safe no-op. Both wrappers expose Get, Has, Delete, Size, Capacity,
LoadFactor, Keys, Entries, Iterator and Clone; OA also exposes Tombstones.
Nil receiver reads/Delete/Clone/Iterator are empty. Non-nil zero maps
initialize on Set/Clear, following their backend capacity policy.

Each wrapper owns an unexported backend pointer and `sync.RWMutex`. Set,
Delete and Clear take the write lock; all reads and snapshot/Clone/Iterator
creation take the read lock. Clone owns a fresh lock and detached key storage.
Iterator captures the backend sorted snapshot while locked, then Next runs
without a map lock. Returned key bytes are copied, generic V values shallow.
A single cursor's Next is not synchronized across callers; external V
referents and input key slices require caller-side synchronization. No
shared Set interface disguises the different backend outcomes.

Bounded verification checks each wrapper against an independent byte-key
association-list model for two-operation concurrent histories with observed
real-time precedence, a replayable serial fuzz driver, deterministic
channel-handshaked snapshot interleavings, race-enabled writers/readers and
an external module consumer. This is not a proof of general linearizability
or a lock-free/performance/cache claim. SAT is not useful for this wrapper
delivery item; hardware counter work remains separate.
