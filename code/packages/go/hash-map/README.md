# Go byte-key HashMap

`HashMap[V]` stores generic values under byte keys. This package currently
adapts Go's built-in map; it is not the from-scratch chaining or open-addressed
implementation described in DT18. The other implementations have separate
modules; local timing/allocation evidence does not establish cache effects.

`Iterator()` captures sorted `Entries()` once. `Next()` returns a fresh key
copy and shallow value copy, then advances. Later map writes do not change
the cursor; nil/zero maps yield an empty cursor, and exhaustion stays false.

```go
m := hashmap.New[int]()
m.Set([]byte("alpha"), 7)
value, present := m.Get([]byte("alpha"))
_ = value
_ = present
for _, entry := range m.Entries() {
    // Entries are sorted by raw key bytes.
    _ = entry
}
```

Keys compare by exact byte content; nil and empty slices are the same key.
Embedded NUL and non-UTF-8 bytes are supported. `Set` copies its key input,
and `Keys`, `Entries`, and `Clone` copy key bytes. The returned key slices can
be modified without changing the map. `Clone` has independent membership and
overwrites, but values of generic type `V` are copied shallowly: pointers,
maps and slices inside values can still be shared.

`Get` returns `(zero, false)` for a missing key. `Delete` returns whether a key
existed; `Clear` removes all entries. `Keys` and `Entries` return keys in raw
byte lexicographic order. A non-nil zero-value `HashMap[V]` is usable. On a
nil receiver, queries return empty results and `Clone` returns a new empty
map, while `Set` and `Clear` panic. The map has no synchronized access; do not
read and write it concurrently without external locking.

The package's [state profile](../../../specs/DS-HASH-MAP-GO-STATE-MODEL.md)
and [verification receipt](../../../specs/DS-HASH-MAP-GO-STATE-MODEL-VERIFICATION.md)
give the exact bounded model, fuzz and external-consumer evidence. The package
is importable by Go module path, but that does not imply registry publication.

The shared [ownership and nil matrix](../../../specs/DS-HASH-MAP-GO-OWNERSHIP-NIL.md)
records compatibility differences across all four Go map packages.
