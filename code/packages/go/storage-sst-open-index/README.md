# storage-sst-open-index

This package opens an SST table's checked directory and index from
`io.ReaderAt`. It reads the fixed footer first and then exactly the framed
index extent. The index trailer and restart block are validated, and every
referenced data handle is resolved below the metaindex.

```go
index, err := storagesstopenindex.Open(readerAt, fileSize)
if err != nil {
    return err
}
for _, entry := range index.Entries {
    readDataBlock(entry.Key, entry.Extent)
}
```

Keys retain their stored order and are detached. Successful opening performs
two reads. The metaindex and data block contents are not read. Any error
returns a zero `Index`.

Run `sh BUILD` for native tests, coverage, race detection, and vet. The Windows
recipe is `sh BUILD_windows`.
