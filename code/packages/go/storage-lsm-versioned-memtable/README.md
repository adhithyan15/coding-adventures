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

`PrepareBatch` validates a complete mutation list and detaches its keys and
value bytes without changing a table. Its `PreparedBatch` result is an opaque,
copyable immutable value. `InstallPrepared` applies that admitted value to a
serialized table owner without repeating data validation. This split lets a
caller finish all predictable refusal checks before an external durability
step, then install the same prepared records after that step succeeds.
`ApplyBatch` remains the convenience operation that prepares and installs in
one call; a late invalid mutation leaves the table unchanged. Caller buffers
must remain stable while the synchronous preparation call runs. Deletion
payloads are ignored and normalized to nil during preparation.

`Freeze` captures the currently stored records in canonical internal-key order.
The resulting `FrozenRun` is a copyable immutable value. `Len` reports the
captured record count, `EntryAt` returns detached internal-key and value bytes,
and `Get` resolves a snapshot directly in the ordered run without rebuilding an
index. Returned values are detached. Freezing an empty or zero-value table
produces an empty run. Later changes to the source affect only later frozen
generations.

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

prepared, err := storagelsmversionedmemtable.PrepareBatch([]storagelsmversionedmemtable.Mutation{
    {UserKey: []byte("account/7"), Value: []byte("closed"), Sequence: 4, Kind: internalkey.KindValue},
})
if err != nil {
    return err
}
if err := table.InstallPrepared(prepared); err != nil {
    return err
}

run := table.Freeze()
snapshot, err := run.Get([]byte("account/7"), 3)
if err != nil {
    return err
}
if snapshot.Kind == storagelsmversionedmemtable.ReadValue {
    use(snapshot.Value)
}

entry, ok := run.EntryAt(0)
if ok {
    use(entry.InternalKey)
}
```

The zero value is ready to use. Copying a table after its first write shares
the index, so callers should keep and pass a pointer. A table has one mutable
owner: callers must serialize access that overlaps writes. Snapshot assignment,
on-disk publication, and concurrent publication are separate contracts.

Run `sh BUILD` for tests, race detection, and vet.

The JSON traces store sequence and snapshot fields as decimal strings so
consumers can parse the full 56-bit range as exact integers.
