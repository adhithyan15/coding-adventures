# storage-leveldb-log-fragment

This package encodes and decodes one physical LevelDB 1.23 log record within a
single 32,768-byte block. The seven-byte header contains the masked CRC-32C,
payload length, and one of the FULL, FIRST, MIDDLE, or LAST fragment kinds.
The checksum covers the raw type byte followed by the exact payload.

```go
frame, err := storageleveldblogfragment.Encode(offset, storageleveldblogfragment.Full, payload)
fragment, consumed, err := storageleveldblogfragment.Decode(offset, streamBytes)
raw, rawWidth, err := storageleveldblogfragment.DecodeFrame(offset, streamBytes)
```

`Decode` is strict: it rejects unknown type bytes before checking their CRC.
`DecodeFrame` checks the same bounded extent and raw-byte checksum but preserves
any type byte for compatibility replay. Both return one frame width, leave
following bytes available, and return detached payloads. This package does not
sequence fragments, reassemble records, or interpret block padding.

Run `sh BUILD` for native coverage, race, and vet checks. Run
`sh BUILD_windows` for the same Windows build-plan command list.
