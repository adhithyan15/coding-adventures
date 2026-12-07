# storage-sst-data-extents

This package resolves an ordered set of SST data block handles into checked
physical extents. It includes each block's trailer when checking containment
and order. Adjacent ranges and gaps are allowed, while overlap and reversed
order are rejected.

```go
extents, err := storagesstdataextents.Resolve(handles, metadataStart)
if err != nil {
    return err
}
readDataBlocks(extents)
```

The resolver accepts at most 16,384 handles, preserves lower handle and
extent errors, and returns no partial slice on failure. It does not read files
or interpret keys.

Run `sh BUILD` for native tests, coverage, race detection, and vet. The Windows
recipe is `sh BUILD_windows`.
