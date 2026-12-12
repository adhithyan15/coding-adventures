# DB13c5 — Encode the stable B+ root catalog page

Reserve one data page for the root identity. A WAL transaction
can replace the whole catalog page together with the node pages
its new root reaches.
[Record framing](DB10b-storage-record-frame.md) · [Page I/O](DB11b-go-page-io.md)

Add the pure Go package `storage-bplus-root-page`.

```go
type Root struct {
    Present bool
    PageID int64
}

func Encode(width int64, pageID int64) ([]byte, error)
func Decode(page []byte) (Root, error)
```

The first 32 bytes contain one DBRF version-one frame with a
16-byte payload. Payload offsets 0 through 3 hold ASCII
`DBRT`. Offset 4 is version 1. Offsets 5 through 7 are zero.
Offsets 8 through 15 hold the root page ID plus one as unsigned
little endian. Valid wire values are one through
9,007,199,254,740,991. Remaining physical page bytes are zero.
An entirely zero page represents an uninitialized root.

Encode validates width from 32 through 65,536 inclusive with
`ErrRootWidth`, then the signed page ID with `ErrRootID`.
Use the admitted frame codec, preserve its error and return
detached bytes. The caller owns reservation membership and
separation of the root from the catalog page.

Decode checks width, then trailing zero padding using
`ErrRootPadding`. A zero prefix yields zero Root and nil error.
Otherwise decode through DBRF and preserve its error. Use
`ErrRootHeader` for a wrong payload size, magic, version or
reserved bytes. Check the unsigned link and return
`ErrRootID` for the refused range. A valid record yields
`Present=true` and its relative ID. Every refusal yields
zero Root.

Compare exact framed bytes and independent CRC, blank pages,
the maximum width and ID, malformed padding, mixed header
errors and sliced input ownership. Run both build lists,
coverage, race, vet, guided inputs and clean mutation controls
for admitting a zero wire ID and ignoring nonzero padding.

## Local verification

The implementation is in `bcdeeb60623`. An independent caller
checked 154 width and ID combinations, 60 exact bitwise CRC
images and all 256 single-bit changes to one encoded frame.
Malformed framing preserved the lower codec's error identity.
Both command lists passed at 97.3% statement coverage with
race, vet, tidy, 100,000 guided inputs and both clean mutation
controls. Emulated Linux/386 passed.
