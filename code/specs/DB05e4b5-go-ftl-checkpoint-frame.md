# DB05e4b5 — Encode the FTL checkpoint before publishing a bank

Store a bounded owner set and the exact last mixed metadata record in
one canonical frame. This frame describes recoverable contents before
the metadata bank protocol chooses where to store and publish them.
[Quiet checkpoint capture](DB05e4b4-go-ftl-capture-quiet-checkpoint.md) · [Mixed watermark](DB05e4b1-go-restore-ftl-metadata-watermark.md) · [Owner suffix replay](DB05e4b3-go-replay-ftl-mapping-suffix.md)

Add Go `ftl-metadata-checkpoint-record` with a portable codec.

```go
type Record struct {
    LogicalPages, PhysicalPages int64
    Last ftlmetadatarecordslot.Observation
    HasLast bool
    Owners []ftlmappingreplayowners.Owner
}

func Encode(record Record) ([]byte, error)
func Decode(frame []byte) (Record, error)
```

All multibyte fields are unsigned little-endian integers. Offsets
below are byte offsets from the start of the frame. The current
page-map geometry admits at most 64 logical and 128 physical pages.

| Offsets | Contents |
|---|---|
| 0–3 | ASCII `FTLC` |
| 4 | Version `1` |
| 5 | Flags. Bit 0 means the last mixed frame is present. All other bits are zero. |
| 6 | Logical page count |
| 7 | Physical page count |
| 8 | Owner count |
| 9–11 | Zero reserved bytes |
| 12 onward | If present, the 52-byte canonical `FTLM` or `FTLE` frame with its original checksum. |
| Following | One 18-byte cell per owner in ascending logical order. Each cell has one logical byte, one physical byte, eight publication sequence bytes and eight completed-erase generation bytes. |
| Final 4 bytes | Reflected CRC-32C of every preceding byte. |

The length is `16 + 52*HasLast + 18*len(Owners)` bytes and is at most
1,220 bytes. The exact last mixed sequence comes from its embedded
frame. Retain all 64 bits of both sequence fields. Use hexadecimal
strings or bytes for those fields in portable fixtures.

For encoding, validate page-map geometry first. Require a zero
observation when `HasLast` is false. Otherwise use the checked
watermark restore and the appropriate existing frame codec. Apply the
checkpoint owner admission from `ReplayMappingSuffix` with an empty
suffix and the embedded sequence, or sequence zero for an empty
checkpoint. A last mapping frame must address logical and physical
pages in range. If it is a publication, the logical owner must match
that publication's exact physical page, rank and erase generation.
If it is a loss, both named addresses are unowned. A final loss or
erase intent leaves its sequence unavailable to all current owners.
Check these relationships while admitting the checkpoint itself.

Decode rejects lengths outside the frame bound before indexing bytes.
Then check magic, version, known flags, reserved bytes and exact width
declared by the header, in that order. Check the outer checksum before
decoding record fields. Admit geometry, the embedded frame and the
owner set with the same rules as encoding. Preserve each admitted
lower error. Each refusal returns a nil encoded frame or zero decoded
record. A successful round trip allocates detached results, including
any erase mask and owner list.

Publish fixtures for empty state, one live mapping at the final
sequence, a last loss and an obsolete erase intent after its target
generation advanced. Include a maximum-size owner table. Mutate each
bit of representative frames and cross length, flags, geometry,
checksum and recomputed checksum with invalid fields. Match exact
bytes and decoded owner identities against an independent codec. Run
both build lists, race, vet, tidy, 386, guided inputs and clean
controls for bypassing outer CRC and weakening last-publication
consistency. Size physical fragments and bank capacity in DB05e4c.
