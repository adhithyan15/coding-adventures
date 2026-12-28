# Go open-addressing hash map

This Go 1.26 module implements byte-key linear probing with EMPTY, OCCUPIED,
and TOMBSTONE slots. It uses the repository's DT17 FNV-1a-32 hash function.
The existing Go map adapter and separate-chaining module remain independent.

```go
m := openaddressinghashmap.New[int]()
if err := m.Set([]byte("alpha"), 7); err != nil { panic(err) }
value, present := m.Get([]byte("alpha"))
_ = value
_ = present
```

`NewWithCapacity` accepts any initial slot count in `1..MaxSlotCapacity`
(1,048,576) and returns an error wrapping `ErrInvalidCapacity` otherwise.
Default capacity is 16. Before a distinct insert would raise live load beyond
3/4, the table doubles once until the maximum. An initial capacity of one
grows to two on its first insert. At maximum capacity, occupancy may rise to
100%; a new key then returns `ErrTableFull` without changing the table, while
an overwrite still succeeds.

Lookup crosses tombstones and ends at the first empty slot or after one full
table cycle. Deletion clears key/value references and leaves a tombstone so
later colliding keys remain reachable. Insertion reuses the first tombstone
on its probe path. When at least half the slots are tombstones and no growth
is needed, the table rehashes at the same capacity. `Tombstones()` reports the
current count. `Clear` releases entries/tombstones while keeping capacity.

Nil and empty keys identify the same byte sequence. `Set` copies input key
bytes; sorted `Keys`/`Entries` snapshots and `Clone` own copied key bytes.
`Iterator()` captures sorted entries once; each `Next()` returns a fresh key
copy and shallow value copy. Later writes do not change the cursor. Nil/zero
maps yield empty cursors, and exhaustion is stable.
Generic values are shallow copies. A non-nil zero value initializes 16 slots
on first Set or Clear. Nil queries return empty results, nil Clone returns a
new empty map, nil Set returns `ErrNilMap`, and nil Clear does nothing. These
last two outcomes intentionally differ from the adapter/chaining nil panics.
The map is not synchronized for concurrent access.

FNV-1a-32 is non-cryptographic. Probe length can reach capacity for crafted
collisions, and sorted enumeration adds key comparison work. No speed or
cache benefit is claimed without matched measurements. See the
[contract](../../../specs/DS-HASH-MAP-GO-OPEN-ADDRESSING.md) and
[verification receipt](../../../specs/DS-HASH-MAP-GO-OPEN-ADDRESSING-VERIFICATION.md).

The shared [ownership and nil matrix](../../../specs/DS-HASH-MAP-GO-OWNERSHIP-NIL.md)
records compatibility differences across all four Go map packages.
