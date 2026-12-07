# storage-sst-table-footer

This standalone codec reads and writes the 48-byte LevelDB 1.23 table footer. It packs canonical metaindex and index block handles into the first 40 bytes, requires zero padding after them, and writes the fixed little-endian table magic in the last eight bytes.

```go
footer := storagessttablefooter.Footer{
    Metaindex: storagesstblockhandle.Handle{Offset: 12, Size: 34},
    Index:     storagesstblockhandle.Handle{Offset: 56, Size: 78},
}
encoded, err := storagessttablefooter.Encode(footer)
if err != nil {
    return err
}
read, err := storagessttablefooter.Decode(encoded)
if err != nil {
    return err
}
use(read)
```

The codec preserves the block-handle unset-field refusals and adds footer length, magic, and padding errors. It does not inspect files, blocks, payload extents, overlap, or trailers.

Run `sh BUILD` for native tests, coverage, race checks, and vet. `sh BUILD_windows` provides the Windows recipe.
