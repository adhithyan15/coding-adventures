# storage-leveldb-log-stream-read

This package reads strict LevelDB 1.23 logical records from a stable
`io.ReaderAt` view. It opens physical blocks only as needed, walks checked
fragments in order, and returns a logical record only when a FULL fragment or
a complete FIRST-to-LAST chain has been assembled.

```go
reader, err := storageleveldblogstreamread.New(file, observedSize, maxRecordBytes)
if err != nil {
    return err
}
for {
    record, ok, err := reader.Next()
    if err != nil {
        return err
    }
    if !ok {
        break
    }
    consume(record.Offset, record.Bytes)
}
```

The caller must serialize each reader's use and keep the selected file view
stable. Returned offsets point to the first physical fragment. A failure is
sticky and reports the exact physical error position. This strict reader does
not resynchronize after corruption or silently discard an incomplete tail.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
