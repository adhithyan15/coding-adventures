# storage-sst-restart-block

This standalone Go package encodes an ordered sequence of opaque key/value
pairs as the uncompressed restart-block payload used by LevelDB-style tables.
It does not sort keys or frame a complete SSTable file. The caller owns key
ordering and any file-level checksums, compression, or handles.

```go
block, err := storagesstrestartblock.Encode([]storagesstrestartblock.Entry{
    {Key: []byte("a"), Value: []byte{1}},
    {Key: []byte("ab"), Value: []byte{2, 3}},
}, 2)
if err != nil {
    return err
}
use(block)
```

`Encode` preserves entry order, prefix-compresses each non-restart key against
the preceding key, writes minimal unsigned varints and appends little-endian
restart offsets plus their count. The interval must be 1 through 16,384, the
entry count is capped at 16,384, and the complete block is limited to 1 MiB.
The returned block owns its bytes and does not alias the input entries.

`Open` validates the complete restart table and every entry before returning an
immutable `Block`. It also owns a copy of the input bytes. Each `Block.Cursor`
creates an independent sequential reader. A cursor returns detached key and
value bytes and is intended for one caller at a time. Use separate cursors to
read one block concurrently. The zero `Block` is an empty block. Decoding
reconstructs only one prior key at a time, rather than retaining all expanded
keys in memory.

`Block.EntryCount` and `Block.RestartCount` return immutable metadata recorded
during that validation. They do not create cursors or reconstruct keys. A zero
`Block` reports `(0, 0)`, while the canonical encoded empty block reports
`(0, 1)` because it contains one restart offset.

`NewBuilder` admits a restart interval and `Add` appends entries in supplied
order. The builder retains packed entry bytes and a detached copy of only the
last key. An append that exceeds the entry or byte bound leaves the prior
builder unchanged. `Snapshot` emits a detached complete block and can be called
repeatedly. The zero builder can snapshot the canonical empty block, but `Add`
requires an interval set by `NewBuilder`. Builders are single-owner and are not
safe for concurrent mutation.

Run `sh BUILD` for native tests, coverage, race checks, and vet. The Windows
recipe is `sh BUILD_windows`.
