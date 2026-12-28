# Go separate-chaining hash map

This Go 1.26 package implements a byte-key hash map with bucket slices and
separate chaining. It uses the repository's DT17 `FNV-1a-32` implementation
for bucket selection. The existing Go `hash-map` module remains a separate
adapter over Go's built-in map; this package lets learners inspect actual
collision chains and resize behavior.

```go
m := separatechaininghashmap.New[int]() // 16 buckets
m.Set([]byte("alpha"), 7)
value, present := m.Get([]byte("alpha"))
_ = value
_ = present

small, err := separatechaininghashmap.NewWithCapacity[int](2)
if err != nil { panic(err) }
small.Set([]byte("a"), 1)
small.Set([]byte("b"), 2) // still two buckets, load factor 1
small.Set([]byte("c"), 3) // grows to four buckets before insertion
```

The checked constructor accepts 1 through `MaxBucketCapacity` (1,048,576)
buckets and returns an error wrapping `ErrInvalidCapacity` otherwise. A
distinct insert when size equals capacity doubles buckets, up to this maximum.
At the maximum, inserts continue in longer chains; entry count is not bounded
by the bucket limit. `Clear` retains bucket capacity. A non-nil zero-value
map lazily obtains 16 buckets on `Set` or `Clear`; `Capacity` and `LoadFactor`
are zero before that first mutation.

Nil and empty byte slices are the same key. `Set` copies input keys; `Keys`,
`Entries`, and `Clone` return independent key-byte storage. Entries and keys
are sorted by ascending raw bytes. `Clone` keeps independent membership and
capacity, but generic values are shallow copies. `Keys` and `Entries` are
snapshots for iteration. `Iterator()` captures those sorted entries once;
`Next()` returns a new key copy and shallow value copy. Later map writes do
not change the cursor. Nil/zero maps yield empty cursors, and exhaustion is
stable. Nil-receiver queries are empty and
`Clone` yields an empty map; nil-receiver `Set` and `Clear` panic. The type
does not synchronize concurrent calls.

FNV-1a-32 is non-cryptographic. A long adversarial collision chain can make
operations linear in chain length; rehashing costs work proportional to stored
key bytes and entries. Sorted enumeration adds comparison work. No speed or
cache benefit is claimed without paired measurements. See the
[contract](../../../specs/DS-HASH-MAP-GO-CHAINING.md) and
[verification receipt](../../../specs/DS-HASH-MAP-GO-CHAINING-VERIFICATION.md).

The shared [ownership and nil matrix](../../../specs/DS-HASH-MAP-GO-OWNERSHIP-NIL.md)
records compatibility differences across all four Go map packages.
