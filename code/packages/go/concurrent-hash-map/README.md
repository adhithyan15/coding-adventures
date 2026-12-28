# Concurrent Go HashMap

This opt-in Go 1.26 module wraps the existing byte-key HashMap adapter with
`sync.RWMutex`. `Set`, `Delete`, and `Clear` take the write lock; `Get`, `Has`,
`Size`, `Keys`, `Entries`, `Clone`, and `Iterator` take the read lock. Each
method is one atomic map operation relative to other wrapper methods.

```go
m := concurrenthashmap.New[int]()
m.Set([]byte("key"), 3)
value, ok := m.Get([]byte("key"))
_, _ = value, ok
```

Keys are copied on Set. `Keys`, `Entries`, `Clone`, and the sorted snapshot
cursor detach key storage. Values are shallow copies, so a referenced value
must be synchronized by its owner. `Iterator()` captures under a read lock;
`Next()` works on that detached snapshot without holding the map lock. A
single cursor is not safe for concurrent calls to `Next`. Do not mutate an
input key slice concurrently with `Set` reading it. Do not copy a map value
after its first use; use `Clone` for independent state and lock ownership.

Nil receiver read operations and Clone/Iterator are empty; nil receiver
Set/Clear panic like the adapter. A zero-value map initializes on Set or
Clear. Run `./BUILD` for vet, race tests, build, and a 3,000-execution
replayable fuzz lane. The verification receipt describes the bounded serial
model, concurrent history checks, and external consumer.

The shared [ownership and nil matrix](../../../specs/DS-HASH-MAP-GO-OWNERSHIP-NIL.md)
records compatibility differences across all four Go map packages.
