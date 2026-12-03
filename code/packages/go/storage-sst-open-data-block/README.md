# storage-sst-open-data-block

This package opens one SST data-block handle within a caller-selected signed
region. It uses the bounded framed-block reader to perform at most one
`ReaderAt` call, validates the uncompressed checksum trailer, then admits the
payload through the checked immutable restart-block codec.

```go
block, err := storagesstopendatablock.Open(reader, handle, dataRegionEnd)
if err != nil {
    return err
}
cursor := block.Cursor()
```

Invalid ranges are refused before I/O. Lower read and codec errors are
preserved, and failures return the zero block. The returned block owns its
encoded bytes and creates independent cursors.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
