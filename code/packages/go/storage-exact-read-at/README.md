# storage-exact-read-at

This package performs one exact `io.ReaderAt` call into a caller-owned byte
slice after checking that its nonnegative offset and signed exclusive end are
representable. An empty destination succeeds without I/O after validating the
reader and offset.

```go
buffer := make([]byte, blockSize)
if err := storageexactreadat.Read(readerAt, buffer, offset); err != nil {
    return err
}
```

The package never retains the slice or allocates a read buffer. Reader errors
are preserved for short reads and for complete reads other than the exact
`io.EOF` sentinel. A short read with no error and an impossible byte count have
distinct typed errors.

Run `sh BUILD` for native tests, coverage, race detection, and vet. The Windows
recipe is `sh BUILD_windows`.
