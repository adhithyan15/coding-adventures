# DB13e4b3b2 — Frame one durable page ownership cell

Store one page generation in a fixed-width cell. Bind every
initialized encoding to the relative data page ID it describes.
A later allocator places these cells and publishes updates through
the Ready WAL.
[Page lifecycle](DB13e4b3b1-go-storage-page-lifecycle.md) · [Record frame](DB10b-storage-record-frame.md) · [Page layout](DB11a-go-page-addressing.md)

Add the Go package `storage-page-ownership-cell`.

```go
func EncodePage(width, pageID int64, state storagepagelifecycle.State) ([]byte, error)
func DecodePage(page []byte, pageID int64) (storagepagelifecycle.State, error)
```

Both operations first require a page width of 56 through
65,536 bytes with `ErrWidth`, then a relative page ID of
0 through 9,007,199,254,740,990 with `ErrPageID`.

Encode validates the state through the pure lifecycle package.
Preserve its exact refusal. The zero unallocated state encodes
as a full all-zero page. A nonzero state uses a 40-byte payload
inside a 56-byte DBRF version-one frame. Fill the remainder of
the page with zeroes.

| Payload bytes | Field |
| --- | --- |
| 0–3 | ASCII `DBOL` |
| 4 | Version 1 |
| 5 | Lifecycle phase |
| 6–7 | Zero |
| 8–15 | Relative page ID plus one |
| 16–23 | Generation |
| 24–31 | Ready epoch |
| 32–39 | WAL commit rank |

All four scalar fields use unsigned 64-bit little-endian encoding.
Return owned page bytes or nil on refusal.

Decode recognizes a full all-zero page as the unallocated state.
For every other page, decode the first 56 bytes through the
frame codec and preserve its exact error. Require the payload
magic and version, a nonzero phase byte and zero reserved bytes
with `ErrCellHeader`. Then require the encoded page
identity to equal the expected relative page ID with
`ErrCellPageID`. Validate the decoded phase, generation and
retirement boundary through the lifecycle validator. Check
trailing zero padding last with `ErrPadding`. Return the
zero state on refusal.

Compare all phases and field boundaries using a separate binary
serializer and CRC-32C. Cross malformed header, matching and
mismatching page IDs, invalid state, frame and padding defects.
Verify vacancy, detach outputs, all single-bit frame changes,
page widths, portable IDs and the retirement epoch and rank.
Run both lists, race, vet, tidy, 386, guided inputs and clean
controls for accepting an aliased initialized cell or an invalid
lifecycle boundary.

## Local verification

Commit `261a2f971f1` matched 18,750 independent encoder decisions,
including 333 exact serialized cells and round trips. The decoder
preserved first-error identity across all 448 single-bit frame flips
and crossed errors in identity, state and padding. Both command
lists reached 98.1% statement coverage. Race, vet, tidy, emulated
Linux/386, Windows/amd64 compilation, 100,000 guided inputs and
both clean controls passed.
