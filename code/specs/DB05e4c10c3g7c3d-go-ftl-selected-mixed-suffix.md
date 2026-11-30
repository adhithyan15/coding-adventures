# DB05e4c10c3g7c3d — Scan a selected mixed checkpoint suffix

Scan the exact physical suffix of one checkpoint bank. Compose the existing
bank layout, extended slot observer, and validated append-prefix transition.
Return newly accepted mapping, data-erase, and lead-erase records in order.
[Three-family observer](DB05e4c10c3g7c3b-go-ftl-checkpoint-suffix-record-slot.md) · [Append prefix](DB05e4c10c3g7c3c-go-ftl-validated-append-prefix.md)

## Native boundary

Add `ftl-checkpoint-mixed-suffix-scan` and reuse the existing layout types.

```go
type Result struct {
    Cursor ftlmetadatareplayorder.Cursor
    Accepted []ftlcheckpointsuffixrecordslot.Observation
    Next ftlmetadatacheckpointlayout.Slot
    HasNext bool
}

func Scan(plan ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, frameBytes int64, initial ftlmetadatareplayorder.Cursor, read func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error)) (Result, error)
```

Compute `SuffixCapacity` and reserve exactly that many suffix slots before
calling the callback. Forward the exact layout refusal. Refuse a nil
callback with `ErrNilReader` after layout validation. A zero-length suffix
returns the original cursor and empty accepted/position fields.

Read each reserved suffix coordinate once in physical order. Observe the
slot through the three-family adapter and pass its state and canonical
frame to the validated append prefix. On `FirstErased`, store that
coordinate as `Next` and set `HasNext`. For `Accepted`, append the exact
owned observation. A spent page, exact duplicate or later erased page
consumes a position without appending. The result has the retained final
cursor. Any read, format, physical or rank refusal returns its exact error
with a zero result. The caller supplies already selected bank identity.

## Evidence

Use admitted layouts in both orientations, including zero-slot and full
suffixes. Cross short sequences of committed families, exact repeats,
cut-spent pages, erased holes, rank gaps and conflicts against an
independent physical and mixed order model. Check all lower refusal
stages, one read per physical coordinate, reusable callback buffers,
maximum rank, and one durable FTLR followed by real FTLM. Keep controls
for skipping an erased hole, retaining an exact duplicate, and dropping
an accepted lead record. Run both native recipes, offline tidy, native
race/vet, 100,000 guided inputs, Linux/386 and Windows AMD64 compilation.
