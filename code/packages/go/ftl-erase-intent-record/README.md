# ftl-erase-intent-record (Go)

This package encodes one retained pre-erase role mask as a fixed 52-byte `FTLE`
frame. `Encode` and `Decode` use the recovery-facing
`ftleraseroleevidence.RetainedIntent` value so media capture and durable record
format share sequence, block, completed generation, and physical-order stale
positions.

The frame stores these little-endian fields:

| Bytes | Field |
|---|---|
| 0–3 | `FTLE` magic |
| 4 | version 1 |
| 5 | erase-intent kind 1 |
| 6–7 | page count, 1–128 |
| 8–15 | nonzero unsigned sequence |
| 16–23 | nonnegative signed block ordinal |
| 24–31 | completed erase generation, at most `2^53−1` |
| 32–47 | stale mask, page `p` at byte `32+p/8`, bit `p%8` |
| 48–51 | CRC-32C of bytes 0–47 |

Encode validates sequence, block, generation, mask width, then nonempty stale
mask. Decode validates length, magic, version, kind, checksum, then sequence,
block, generation, width, unused mask bits, and nonempty stale mask. Both return
zero values on refusal. Decode owns its returned `Stale` slice; re-encoding a
valid decoded value produces the same canonical bytes.

```go
frame, err := ftleraseintentrecord.Encode(intent)
if err != nil {
    return err
}
restored, err := ftleraseintentrecord.Decode(frame[:])
```

The runtime depends only on Go's standard library and the local
`ftl-erase-role-evidence` type. Tests pin both published frames, verify CRC-32C
with an independent bitwise oracle, enumerate every nonempty mask through eight
pages, cover all 52-byte boundaries and field precedence, run seeded round
trips, and provide raw decode and structured round-trip fuzz targets.

The package's native build commands are the three Go lines in `BUILD` and
`BUILD_windows`. The fuzz targets can be run separately:

```sh
go test -run=^$ -fuzz=FuzzDecodeRaw -fuzztime=100000x -parallel=1
go test -run=^$ -fuzz=FuzzRoundTripIntent -fuzztime=100000x -parallel=1
```
