# Go open-addressing byte-key hash map

This new Go 1.26 module at `code/packages/go/open-addressing-hash-map`
implements linear probing with EMPTY, OCCUPIED and TOMBSTONE slot states. It
calls DT17 `hash-functions.Fnv1a32(key)` and chooses a home slot by modulo
capacity; each later probe advances one slot and wraps around. Existing Go
adapter and separate-chaining module APIs and source remain unchanged.

## Public contract and limits

`OpenAddressingHashMap[V]` provides `New[V]()` with 16 slots and
`NewWithCapacity[V](initial int) (*OpenAddressingHashMap[V], error)` accepting
every integer capacity from 1 through `MaxSlotCapacity = 1 << 20`. Other
values return nil and an error wrapping `ErrInvalidCapacity`. Capacities need
not be powers of two. A private limited-capacity constructor allows small
full-table tests; it is not a public memory-limit override.

`Set(key, value) error` copies a new byte key. It searches the complete
linear-probe path (through tombstones, ending at EMPTY or after all slots)
for an existing key before any resize or compaction. Overwrite keeps capacity,
slot position and size, even at a full table. For a distinct key, if
`4*(Size()+1) > 3*Capacity()` and capacity is below its limit, grow once to
twice the slots, clamped at the limit, then rehash live entries. This means
the first distinct insert into initial capacity one grows to two slots before
insertion. At the maximum capacity, live load may exceed 3/4 and reach one.

When growth is not needed and tombstones occupy at least half the slots,
rehash live entries at the same capacity before insertion. Otherwise insert
at the first tombstone on the probe path, or the first empty slot. A lookup
continues across TOMBSTONE and stops at EMPTY (or after a full-capacity
probe); Delete marks the matched slot TOMBSTONE and clears its stored key and
value references. If every slot at maximum capacity is occupied and no
tombstone can be reused, Set returns `ErrTableFull` with no state change. A
delete or clear permits later insertion again. The capacity bound is a hard
bound on live entries here, unlike separate chaining's bucket-only limit.

`Get`, `Has`, `Delete`, `Size`, `Capacity`, `LoadFactor`, `Tombstones`, `Clear`,
`Keys`, `Entries`, and `Clone` expose the same byte-key identity and shallow
generic-value ownership as the adapter/chaining variant. Nil and empty keys
are equivalent; input and returned keys are copied; Keys/Entries are sorted
raw-byte snapshots rather than live iterators. Clear retains current slot
capacity and resets tombstones. Clone preserves slot layout and capacity,
deep-copies key bytes, and shallow-copies `V`. A non-nil zero value lazily
allocates 16 slots on Set or Clear; accessors report zero before that.

Unlike adapter/chaining, nil-receiver `Set` returns an error wrapping
`ErrNilMap`, and nil-receiver `Clear` is a no-op. Nil queries return empty
results and nil Clone returns a new empty default map. This is an intentional
safe API difference, not a change to the other modules. The map is not safe
for concurrent mutation or read/write without external locking.

## Verification and cost boundary

An independent raw-byte association-list oracle checks short exhaustive
mutation histories after every prefix, with seeded and replayable fuzz
histories for longer traces. Directed tests force colliding keys, lookup
across tombstones, first-tombstone reuse, same-cap compaction, exact resize
boundaries, full-table rejection/unchanged state and post-delete recovery.
A separate external module imports this variant, chaining, the adapter and
DT17 with explicit local replacements and compares directed public behavior.

For key length `k` and probe count `p`, a query does O(k + p*k) byte work.
FNV and equality compare raw bytes; worst-case p reaches capacity. Rehash is
linear in live entries plus stored key bytes, and sorted enumeration adds
O(n log n) key comparisons. No performance or cache advantage is claimed
without matched measurements. SAT does not add useful evidence for this
stateful contract; finite tests do not prove arbitrary histories.
