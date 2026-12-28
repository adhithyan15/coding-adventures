# Go separate-chaining byte-key hash map

This is a new Go 1.26 module at `code/packages/go/separate-chaining-hash-map`.
It leaves the existing Go 1.23 `hash-map` adapter unchanged. The new map owns
an array of bucket slices, scans only the selected bucket for a matching raw
byte key, and calls DT17's `hash-functions.Fnv1a32` for bucket selection.
Go's built-in map is not used by this implementation.

## Public contract

`SeparateChainingHashMap[V]` has `New[V]()` (default 16 buckets) and
`NewWithCapacity[V](capacity int) (*SeparateChainingHashMap[V], error)`.
The checked constructor accepts 1 through `MaxBucketCapacity = 1 << 20`;
outside values return nil and an error wrapping `ErrInvalidCapacity`.
`Capacity()` reports bucket count and `LoadFactor()` reports `Size()/Capacity()`;
both return zero on a nil or not-yet-initialized zero-value receiver. A
non-nil zero value lazily allocates 16 buckets on `Set` or `Clear`.

`Set`, `Get`, `Delete`, `Has`, `Size`, `Clear`, `Keys`, `Entries`, and `Clone`
match the existing byte-key adapter's observable semantics: nil and empty
keys identify the same key; input keys are copied; returned Keys/Entries and
Clone keys have separate byte storage; values `V` are copied shallowly;
Get returns `(zero, false)` for absence and Delete returns an existence bool.
Keys/Entries are sorted by ascending raw byte order and are independent
snapshots, not live iterators. Nil-receiver queries and Clone return empty
results; Set/Clear on nil receivers panic, as in the adapter.

An overwrite does not grow or move the key. Before inserting a distinct key
when `Size()==Capacity()`, the map doubles bucket count, clamping at
`MaxBucketCapacity`. The existing entries are rehashed into the new buckets.
At the maximum bucket count, distinct inserts still append to chains and
load factor can exceed one. The limit bounds bucket-array capacity, not
entry count or key length. `Clear` removes entries and releases their key/value
references while retaining the current bucket capacity. `Clone` preserves
capacity and duplicates bucket/key storage but does not deep-copy `V`.

The bucket index is `FNV-1a-32(key) mod Capacity()`. For key length `k` and
selected chain length `c`, lookup/delete/overwrite take O(k + c*k) worst-case
byte work. A new insertion is similar absent growth; rehash costs O(total
stored key bytes + number of entries). FNV is non-cryptographic, and an
adversarial collision set can make a chain O(n). Sorted Entries/Keys add
O(n log n) key comparisons plus key-copy work. No speed or cache benefit is
claimed until paired measurements exist.

## Verification boundary

Independent raw-byte association-list histories will validate the new map
after each operation, without using bucket internals as an oracle. The
external consumer compares the new map and existing adapter on directed
public operations. Directed cases force a shared bucket and delete its head,
middle and tail, check the load-one growth boundary, overwrite without growth,
key copying, clone independence, zero/nil behavior and invalid capacities.
Seeded histories and native fuzz replay bounded byte operations. A separate
Go module imports the variant, adapter and DT17 hash module using explicit
local `replace` directives. SAT does not add useful evidence for this
stateful implementation; finite tests are not a general proof.
