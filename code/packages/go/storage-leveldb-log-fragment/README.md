# storage-leveldb-log-fragment

This package encodes and decodes one physical LevelDB 1.23 log record within a
single 32,768-byte block. The seven-byte header contains the masked CRC-32C,
payload length, and one of the FULL, FIRST, MIDDLE, or LAST fragment kinds.
The checksum covers the kind byte followed by the exact payload.

```go
frame, err := storageleveldblogfragment.Encode(offset, storageleveldblogfragment.Full, payload)
fragment, consumed, err := storageleveldblogfragment.Decode(offset, streamBytes)
```

`Decode` uses the signed block-relative offset and reports exactly one frame's
width. Bytes after that frame remain available to the caller. A decoded payload
is detached. This package does not sequence fragments, reassemble records,
or interpret block padding.

Run `sh BUILD` for native coverage, race, and vet checks. Run
`sh BUILD_windows` for the same Windows build-plan command list.
