# DB05e4c10c3g7c3e — Encode a checkpoint whose final record is FTLR

Carry a settled checkpoint-lead erase intent in the exact final-record
position of a metadata checkpoint. The checkpoint uses its rank and
full bytes to continue the mixed stream and identify retries. The earlier
FTLC version remains the format for legacy checkpoints. This version
retains historical identity. Selected authority and active erase evidence
come from later mount and binding operations.
[Lead intent](DB05e4c10c3g7c1-go-ftl-checkpoint-lead-erase-intent-frame.md)

## Native boundary

Add the pure package `ftl-metadata-lead-checkpoint-record`.

```go
type Record struct {
    LogicalPages, PhysicalPages int64
    Last ftlcheckpointleaderaseintentrecord.Record
    Owners []ftlmappingreplayowners.Owner
}

func DeclaredLength(prefix []byte) (int64, error)
func Encode(record Record) ([]byte, error)
func Decode(frame []byte) (Record, error)
```

Use the existing FTLC size constants and framing error sentinels. Use the
same geometry bounds and exact lower page-map errors. Use the FTLR codec
for the mandatory final record and reuse the existing mapping-owner
projection for validating and detaching checkpoint owners. The final
FTLR sequence is the checkpoint watermark. Owners must have publication
ranks strictly below it. Once the existing owner projection has admitted
the owners, equality with the watermark returns `ErrOwnerConsistency`
from the existing FTLC package.

## Canonical frame

| Bytes | Field |
|---|---|
| 0–3 | ASCII `FTLC`. |
| 4 | Version 2. |
| 5 | Flags exactly `01`, meaning a final record is present. |
| 6–8 | Logical pages, physical pages, and owner count, one byte each. |
| 9–11 | Zero. |
| 12–63 | One exact 52-byte FTLR frame. |
| 64 onward | Owner rows in ascending logical order. |
| Final 4 | Little-endian CRC-32C of every preceding byte. |

Each owner row is 18 bytes. Logical and physical page consume one byte
each. Publication sequence and completed erases consume eight bytes each,
little endian. Total length is `68 + 18*owner_count`. Owner count is at
most 64, and the underlying owner rules constrain the actual geometry.

`Encode` validates geometry, exact FTLR fields, owner projection, then
the last-rank exclusion. Return nil and exact underlying error on refusal.
`DeclaredLength` reads only the 12-byte header and checks length,
magic, version, flags, reserved fields, and bounded declared width in that
order. A refusal returns zero and the exact existing FTLC error.

`Decode` checks the full length range 68–1220, header, exact computed
length, checksum, geometry, FTLR, owner projection, and rank exclusion in
that order. Propagate exact lower errors and return the zero record on
refusal. A valid result owns roles and owner rows. Re-encoding it gives
the original bytes. The existing 52-byte FTCA V2 can bind the unchanged
length range, final sequence, and outer trailing checksum.

## Evidence

Pin independent full byte/CRC vectors across both banks, high sequence,
empty owners, multiple ordered owners, and maximum owner count and size.
Compare exact nested and outer refusal precedence, malformed owner
coordinates and ranks, canonical round trips and detachment. Include
the exact old FTLC V1 `ErrVersion` on this shape and an existing FTCA V2
encode/decode that binds length, checksum and final rank. Only the
reader integration later selects both versions. Keep named controls for
ignoring outer CRC and allowing an owner at the final FTLR rank. Run both
recipes, offline tidy, native race/vet, 100,000 guided inputs, Linux/386
execution and Windows AMD64 compilation.
