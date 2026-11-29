# DB12d6c1 — Encode the durable WAL frontier

A frontier record names the physical WAL commit rank authorized by one
epoch and generation. Keep the byte format independent of mirror
selection, publication, and recovery.
[Frontier design](DB12d6b-go-wal-commit-witness.md#separate-prioritized-design-db12d6c-safe-suffix-truncation) · [Frame](DB10b-storage-record-frame.md)

Add the Go package `storage-wal-frontier-record`.

```go
const FrameBytes = 48

type Record struct {
    Epoch         uint64
    Generation    uint64
    LastCommitLSN uint64
}

func Encode(record Record) ([]byte, error)
func Decode(frame []byte) (Record, error)
```

Encode a 32-byte payload in one DBRF version-1 frame.

| Payload offset | Width | Meaning |
|---|---:|---|
| 0 | 4 | ASCII `DBWF` |
| 4 | 1 | Frontier payload version 1 |
| 5 | 1 | Final publication guard value 0 |
| 6 | 2 | Reserved zero bytes |
| 8 | 8 | Epoch, unsigned little-endian |
| 16 | 8 | Generation, unsigned little-endian |
| 24 | 8 | Commit rank, unsigned little-endian |

Epoch and generation range from 1 through 9,007,199,254,740,991.
Commit rank ranges from 2 through the same ceiling. Generation 1
pairs with commit rank 0 to represent the epoch baseline. Check the
numeric fields in order as epoch, generation, and commit rank, with
`ErrEpoch`, `ErrGeneration`, and `ErrCommitLSN` respectively.
Return an independent frame on success and nil on failure.

Decode requires exactly 48 bytes, with `ErrWidth` for any other size.
Preserve the lower DBRF error before checking the four payload
conditions in order, `ErrKind`, `ErrVersion`, `ErrGuard`, and
`ErrReserved`. Check the record fields with the same rules as Encode.
Return the zero record at each refusal. A decoded value conveys the
frame's fields. Mirror authority, layout bounds, and admissible WAL
transactions are part of the later selection and preflight contracts.

Test against an independent frame encoder and CRC-32C calculation.
Cross zero, one, two, the portable ceiling and overflowing values,
multiple intersecting refusals, all shorter and longer sample widths,
and all 384 single-bit changes in selected exact frames. Include
otherwise-valid DBRF frames with a wrong kind, version, guard and
reserved bytes. Check ownership and fixed capacity before copying
payload bytes. Run both command lists, race, vet, tidy, emulated 386,
guided inputs, and controls for admitting a staged guard or rank 1.
