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

Run `sh BUILD` for native tests, coverage, race checks, and vet.
