# DB12d6b2a — Store one commit witness in a fixed Go WAL slot

Place the witness frame in the current fixed-width WAL page
envelope. Give the opt-in scanner a typed distinction between
vacancy and a malformed witness page.
[Witness frame](DB12d6b1-go-wal-commit-witness-codec.md) · [WAL page slot](DB12b1-go-wal-page-slot.md)

Add the Go package `storage-wal-witness-page`.

```go
func EncodePage(pageBytes int64, witness storagewalcommitwitness.Witness) ([]byte, error)
func DecodePage(page []byte) (storagewalcommitwitness.Witness, bool, error)
```

Use the existing WAL page width bounds of 48 through 65,536 bytes
and the existing page error identities. Encode checks the width
with `ErrPageSize`, then uses the witness frame codec and preserves
its first error. Write the 44-byte frame length as an unsigned
32-bit little-endian value, followed by the frame and zero padding.
Return owned bytes on success and nil bytes on refusal.

Decode checks the width first. An all-zero page returns the zero
witness, false and nil. A zero length with any nonzero following
byte returns `ErrVacantPageContents`. A nonzero length smaller
than 44 or beyond the remaining width returns `ErrSlotFrameLength`.
Decode the complete framed bytes through the witness codec and
preserve its error. Check the page padding last with `ErrPadding`.
Return the decoded witness and true only after every check.
Refusals return the zero witness, false and the first error.

Compare exact output with independent frame and page bytes. Cross
minimum and maximum widths, length, checksum, page padding and
witness fields, including overlapping defects. Verify vacancy,
ownership, every byte-prefix cut of a 112-byte witness page and
the kind refusal for a valid legacy transaction frame. Run both
build lists, race, vet, tidy, Linux/386, guided inputs and two
clean controls for admitting false vacancy and ignoring padding.

## Local verification

Commit `3ca10ea5967` matched exact independently encoded pages through
width 65,536 and all 113 prefixes of a 112-byte page. The independent
caller checked lower error precedence, input ownership and the legacy
kind refusal. Both lists reached 100% statement coverage. Race, vet, tidy,
emulated Linux/386, Windows/amd64 compilation, 100,000 guided inputs and
both clean controls passed. Discovery preserved 6,067 package rows and
6,066 Linux recipes and added five expected edges.
