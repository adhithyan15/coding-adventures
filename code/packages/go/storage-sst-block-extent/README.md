# storage-sst-block-extent

This package resolves an SST block handle into a signed, half-open byte range
inside a caller-selected region. It combines the canonical block handle's
payload size with the checked five-byte uncompressed trailer length. It does
not access a file or decide which file region a caller should use.

```go
extent, err := storagesstblockextent.Resolve(
    storagesstblockhandle.Handle{Offset: 128, Size: 4096},
    footerStart,
)
if err != nil {
    return err
}
readAt(buffer, extent.Offset, extent.Length)
```

The exclusive region end may be met exactly. Negative ends, unset handles,
oversized payloads, and extents outside the region are refused with a zero
result. Comparisons happen before signed conversion or addition.

Run `sh BUILD` for native tests, coverage, race detection, and vet. The Windows
recipe is `sh BUILD_windows`.
