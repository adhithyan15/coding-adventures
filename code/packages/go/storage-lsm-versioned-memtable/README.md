# storage-lsm-versioned-memtable

This package composes the standalone `skip-list` and
`storage-lsm-internal-key` libraries into a mutable, in-memory version table.
`Put` stores a value version, while `Delete` stores a deletion marker. Both
operations identify an entry by the exact user-key and sequence pair, so a
repeat write at the same internal key replaces that entry's value.

`Get(userKey, snapshot)` seeks from the snapshot's value-kind probe and then
confirms the result belongs to exactly that user key. A returned deletion
shadows older values. `ReadKind` distinguishes missing keys, present values
(including empty values), and deletion markers. Returned values do not alias
the table's storage.

```go
table := storagelsmversionedmemtable.New()
if err := table.Put([]byte("account/7"), []byte("open"), 3); err != nil {
    return err
}

result, err := table.Get([]byte("account/7"), 3)
if err != nil {
    return err
}
if result.Kind == storagelsmversionedmemtable.ReadValue {
    use(result.Value)
}
```

The zero value is ready to use. Copying a table after its first write shares
the index, so callers should keep and pass a pointer. A table has one mutable
owner: callers must serialize access that overlaps writes. Snapshot assignment,
immutable handoff, iteration, and concurrent publication are separate layers.

Run `sh BUILD` for tests, race detection, and vet.
