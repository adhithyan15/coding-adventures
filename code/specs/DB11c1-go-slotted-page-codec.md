# DB11c1 — Encode a fixed-width slotted data page

Give records stable slot positions inside one data page. The header
and slot directory grow from the front. Live payloads pack backward
from the end. A removed slot retains its ordinal and uses no payload
space.
[Page addressing](DB11a-go-page-addressing.md) · [Page I/O](DB11b-go-page-io.md)

Add the pure Go package `storage-slotted-page`.

```go
type Slot struct {
    Live bool
    Data []byte
}

func Encode(width int64, slots []Slot) ([]byte, error)
func Decode(page []byte) ([]Slot, error)
```

The page width is between 12 and the page layout limit, inclusive.
The header occupies 12 bytes. It has ASCII magic `DBSP` at offsets
0 through 3, version 1 at offset 4, zero reserved bytes at offsets 5
through 7, and a little-endian unsigned 32-bit slot count starting
at offset 8. Each following directory entry has two little-endian
unsigned 32-bit words for its absolute payload offset and length.

The slot ordinal is the directory index. The zero offset and zero
length pair denotes a removed slot. Other entries name live records.
A live empty record has a positive offset and zero length. Encode it
at the current payload end, which can be the exclusive page end.
For each live entry in ascending ordinal order, subtract the payload
length from the current end, write that exact offset and length into
the directory, and copy the payload to the resulting interval.
The unused gap between directory and payload contains zeros.

Encode checks width, then whether the complete directory fits, and
then visits slots in ordinal order. Preserve `ErrPageWidth` and
`ErrSlotCount` for the first checks. A removed slot with a nonempty
payload returns `ErrRemovedPayload`. A live slot extending into the
directory returns `ErrPageFull`. Refusals return nil bytes.

Decode checks width, magic, version, reserved bytes and directory
count in that order, with `ErrPageWidth`, `ErrPageMagic`,
`ErrPageVersion`, `ErrReserved` and `ErrSlotCount` respectively.
Visit the directory in ordinal order. For each live entry, require
the declared length to fit between the directory and the current
payload end. Its offset must equal the resulting packed position.
Use `ErrSlotPlacement` for a malformed entry. Then require a zero
unused gap using `ErrPageGap`. Refusals return nil slots.
An empty directory returns nil slots successfully. Successful
results own all returned bytes. The caller keeps inputs stable
through the operation.

Compare with an independent byte encoder and offset model. Exercise
zero slots, live empty records, sparse ordinals, exact fills, signed
width limits, crossed refusals, single-field corruptions, crossed
entries and result ownership. Replay exact bytes in both directions.
Run both build lists, coverage, race, vet, guided inputs and clean
controls for accepting a malformed offset or treating a live empty
slot as removed. Later operations will keep slot ordinals stable
across insertion, deletion and payload compaction.

## Local verification

The implementation is in `1b24bb47335`. An independent byte model
matched 191,394 bounded slot and width combinations, including
9,653 admitted images. It checked detached records, exact
crossed field faults, and the 65,536-byte page with 8,190 slots,
an empty record at the exclusive page end and an impossible
unsigned length. Results matched on Linux/amd64 with race and vet
and in the emulated Linux/386 run.

Both command lists passed on Linux at 98.4% statement coverage
with race and vet. Module tidy, 100,000 guided decoder inputs and
both mutation controls passed. Build discovery added only the
slotted codec and its two expected platform edges.
