# storage-sst-table-directory

This package checks that an SST footer's metaindex and index handles resolve
to complete framed blocks before the fixed footer. It returns the footer
offset and both signed block extents. Ordered gaps are valid, while reversed
or overlapping blocks are refused.

```go
directory, err := storagessttabledirectory.Resolve(footer, fileSize)
if err != nil {
    return err
}
readMetadata(directory.Metaindex, directory.Index)
```

The resolver does not read the file or inspect data-block handles referenced
inside the index. It returns a zero directory for every failure.

Run `sh BUILD` for native tests, coverage, race detection, and vet. The Windows
recipe is `sh BUILD_windows`.
