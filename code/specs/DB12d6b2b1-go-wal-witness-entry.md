# DB12d6b2b1 — Decode one opt-in WAL entry

Dispatch a persisted WAL page to the existing legacy record decoder
or the optional commit-witness decoder. The later reservation scan
uses this operation to admit a physical sequence.
[Legacy slot](DB12b1-go-wal-page-slot.md) · [Witness page](DB12d6b2a-go-wal-witness-page.md)

Add the Go package `storage-wal-witness-entry`.

```go
type Entry struct {
    Record  storagewalrecord.Record
    Witness storagewalcommitwitness.Witness
}
func DecodePage(page []byte) (Entry, bool, error)
```

Start with the legacy slot decoder. On success, preserve vacancy
with the zero entry and false. A present record returns its exact
detached value and leaves the witness field zero. Preserve every
legacy error except the supported witness kind dispatch below.

On the exact legacy `ErrKind`, the legacy decoder has already
admitted the outer width, length, DBRF frame and minimum payload
width. The payload tag is available at page byte 16. If that
byte equals 4, call the witness page decoder and preserve its
valid result or first typed refusal. Return the witness with
the record field zero. An unknown tag preserves the original
legacy kind error. Refusals return the zero entry and false.

Compare exact records and witnesses against independently encoded
pages of several widths. Exercise an ordinary empty page, an
empty-length page with nonzero bytes, all known and unknown tags,
kind four with malformed reserved bytes, checksum and padding,
precedence across simultaneous defects and detached record images.
Run both lists, race, vet, tidy, 386, guided inputs and clean
controls for bypassing the witness decoder or treating all
unknown tags as witnesses.

## Local verification

Commit `7f413ef0ebc` matched 24,576 crossed decisions over all
256 tags, four page widths, four payload widths, reserved bytes and
padding. The independent caller checked exact legacy error parity
and detached redo images. Both lists reached 100% statement
coverage. Race, vet, tidy, Linux/386, Windows/amd64 compilation,
100,000 Go fuzz executions and both named controls passed.
Discovery preserved 6,070 package rows and 6,069 Linux recipes,
adding six expected dependency edges.
