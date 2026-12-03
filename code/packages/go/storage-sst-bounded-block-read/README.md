# storage-sst-bounded-block-read

This package reads one SST block through `io.ReaderAt`. It resolves the
canonical block handle against a caller-provided exclusive region end before
allocating or reading, then requests exactly the payload and five-byte trailer
in one call through `storage-exact-read-at`. Trailer type and checksum
validation use the checked SST trailer codec.

```go
payload, err := storagesstboundedblockread.Read(readerAt, handle, footerStart)
if err != nil {
    return err
}
use(payload)
```

The returned payload owns its bytes. The exported short-read, invalid-count,
and nil-reader sentinels are identical to the shared exact-read package's
sentinels. A short read, reader fault, invalid extent, or invalid trailer
returns no payload. `io.EOF` accompanying all requested bytes is accepted, but
another reader error is preserved.

Run `sh BUILD` for native tests, coverage, race detection, and vet. The Windows
recipe is `sh BUILD_windows`.
