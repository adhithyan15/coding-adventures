# storage-sst-block-trailer

This standalone codec frames an opaque uncompressed SST block payload with the LevelDB 1.23 five-byte trailer. The trailer contains compression type `0` followed by the masked Castagnoli CRC-32C of the payload and type byte. Payloads are limited to 1 MiB, including the valid empty payload.

`FramedSize(payloadBytes)` returns the checked payload-plus-trailer extent
without reading or allocating a buffer. It accepts zero through the maximum
payload size and returns `ErrPayloadTooLarge` with a zero size above that limit.
`Encode` uses the same bound before creating its output.

`Encode(payload)` returns a new payload-plus-trailer slice. `Decode(framed)` checks minimum length and payload size before reading the type, then checks the checksum. It returns a detached payload only when all checks pass. The codec does not inspect block contents or handle compression, table indexes, files, or publication.

```go
framed, err := storagesstblocktrailer.Encode(payload)
if err != nil {
    return err
}
blockPayload, err := storagesstblocktrailer.Decode(framed)
if err != nil {
    return err
}
use(blockPayload)
```

Run `sh BUILD` for native tests, coverage, race checks, and vet. `sh BUILD_windows` provides the same Go checks for the Windows build recipe.
