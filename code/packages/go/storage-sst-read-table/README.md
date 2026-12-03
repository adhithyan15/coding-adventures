# storage-sst-read-table

This package opens a checked SST footer and index, admits the separator keys
under a caller comparator, and reads a data block only when a lower-bound
candidate exists.

```go
table, err := storagesstreadtable.Open(reader, fileSize, compare)
if err != nil {
    return err
}
block, found, err := table.SeekBlock(query)
```

Opening validates the metadata and data extents but does not read data blocks.
An unsuccessful search performs no data read. A selected block is bounded by
the start of table metadata and fully checked by the data-block opener. The
caller owns the `ReaderAt` lifetime and must keep its backing bytes stable for
the table's lifetime. Use a concurrency-safe reader and comparator when
sharing a table across goroutines.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
