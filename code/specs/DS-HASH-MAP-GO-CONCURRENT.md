# Opt-in Go concurrent HashMap wrapper

This Go 1.26 module wraps the existing byte-key `HashMap[V]` adapter with
`sync.RWMutex`; the adapter module and its API remain unchanged.
`ConcurrentHashMap[V]` provides `New`, `Set`, `Get`, `Has`, `Delete`, `Size`,
`Clear`, `Keys`, `Entries`, `Clone` and `Iterator`. Write operations hold the
exclusive lock. Queries and snapshot creation hold the read lock. A method
acts as one atomic map operation relative to other wrapper methods.

Keys remain exact byte-content identities, with nil and empty equivalent.
Set copies the input key. Keys/Entries and a cursor's captured entries own
detached key bytes; generic V values are shallow copies. Iterator captures
the adapter's sorted snapshot entirely while read-locked, then releases the
lock. Next traverses that detached snapshot, returns a fresh key copy and
stable exhaustion, and does not lock the map. A cursor is **not** safe for
concurrent calls to Next on that same cursor. Callers must also synchronize
their own mutation of input key slices while Set reads them and of any
referenced V values after retrieval; the wrapper cannot protect those
external objects.

Nil receiver queries, Delete, Clone and Iterator follow the adapter's empty
behavior. Nil receiver Set and Clear panic, matching the adapter. A zero
value initializes on Set or Clear. Clone returns a new independently locked
map with copied key storage and shallow V. The package does not expose its
underlying adapter pointer. Callers must not copy a ConcurrentHashMap value
after first use, following `sync.RWMutex`'s no-copy contract.

Validation includes directed ownership/nil/zero/clone/snapshot controls,
bounded concurrent two-operation histories checked against an independent
serial byte-list model and real-time order, deterministic writer/reader
interleavings, race-enabled external consumer tests and replayable bounded
fuzz histories. This is finite evidence, not a general linearizability
proof. SAT solving and local timing benchmarks are not useful for this
wrapper contract. No lock-free or performance claim is made.
