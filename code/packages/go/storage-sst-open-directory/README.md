# storage-sst-open-directory

This package opens an SST directory from a known-size `io.ReaderAt`. It reads
the final 48-byte table footer once, decodes its canonical handles, and
resolves the metaindex and index extents before the footer. It does not read
those blocks or inspect data-block handles.

```go
directory, err := storagesstopendirectory.Open(readerAt, fileSize)
if err != nil {
    return err
}
readMetadata(directory.Metaindex, directory.Index)
```

The reader and minimum file length are checked before I/O. Decode, exact-read,
and directory errors are returned directly, with a zero directory on failure.

Run `sh BUILD` for native tests, coverage, race detection, and vet. The Windows
recipe is `sh BUILD_windows`.
