# Go hash-map snapshot cursors

The built-in adapter, separate-chaining and open-addressing Go packages each
add the same generic API: `m.Iterator() *Iterator[V]` and
`cursor.Next() (Entry[V], bool)`. Each package's `Entry` is its existing
public type. `Iterator` captures `Entries()` exactly once at construction,
so entries are sorted by raw byte-key order and independent of later map
insert, overwrite, delete, clear or resize. This is a snapshot cursor, not a
live traversal or synchronization primitive.

Every `Next` returns a fresh copy of the key bytes and a shallow copy of V.
Mutating a returned key cannot affect the map, future cursor results or
another cursor. Generic values retain ordinary shallow-copy aliasing.
After the last entry, `Next` always returns the zero Entry and false; a nil
cursor does the same. A nil or zero-value map returns an immediately exhausted
cursor. Creating a cursor does not initialize a zero-value map or alter its
capacity. Early stop requires no close method or resource release.

The three package suites cover empty/nil/zero, sorted binary keys, early
stop/exhaustion, interleaved mutations, returned-key mutation and shallow
value semantics. A separate consumer module checks cross-package parity,
short bounded command histories against an independent byte-key association
list, and replayable bounded-byte fuzz input. All tests are finite evidence;
they do not prove every history. SAT is not useful for this snapshot-copy API.
No cache/performance claim follows from adding the cursor; prior benchmem
measurements remain whole-variant local observations without cache counters.
