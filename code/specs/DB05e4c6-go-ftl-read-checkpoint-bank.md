# DB05e4c6 — Read and bind one NAND checkpoint bank

Use the first fixed page of a bank to locate its variable-position
authority. A committed authority is accepted only with the matching
snapshot and mixed-sequence boundary. The reader can be exercised
with real programmed NAND pages and tapped reads.
[Bank layout](DB05e4c1-go-ftl-checkpoint-bank-capacity.md) · [Fragments](DB05e4c2-go-ftl-checkpoint-fragments.md) · [Authority page](DB05e4c5-go-ftl-checkpoint-authority-page.md)

Add Go `ftl-checkpoint-bank-reader`.

```go
type ReadPage func(slot layout.Slot) (nand.PageState, error)
type Candidate struct {
    Authority  authority.Record
    Checkpoint checkpoint.Record
}
func Read(layout layout.Layout, bank layout.Bank, read ReadPage) (Candidate, bool, error)
```

For every incomplete or refused bank, return a zero Candidate and
false. Propagate lower-layer errors unchanged. Validate the layout
and bank through a minimum-width zero-suffix reservation, then
refuse a nil reader using a named error.

Read the first fragment exactly once. Use the existing protected-page
envelope checker to admit its marker and physical shape. Erased and
Spent return no candidate. From a committed page, measure the FTLC
width using only the header. Reserve that exact width with zero
suffix slots and read its planned authority page. Erased and Spent
again return no candidate. On a committed authority, match its bank
ID to the request, then match its checkpoint width to the declared
width. Use separate named mismatch errors.

Reuse the captured first fragment and read the remaining reserved
fragment pages in order. Reassemble through the existing Unpack
contract. Validate the FTLC trailer against the authority's stored
checksum. Decode the exact checkpoint and match its mixed sequence
to the authority. An empty mixed history uses zero. For a stored
record, use the existing replay cursor's checkpoint restore and
sequence accessors so both mixed record families share the same
identity rule. Preserve distinct checksum and sequence mismatch
errors. A successful return owns its decoded slices. The caller
holds the media view stable through the whole read. A callback may
reuse its byte buffer on the next call. Copy retained fragment bytes
before reading another page.

Record the physical read list for banks with one and several
fragments, including interleaved block coordinates. Exercise
missing, spent and durably programmed authorities, read errors at
each position, equal-width substitution with a different trailer,
an incorrect mixed sequence, and a valid record copied into the
wrong bank. Include lost acknowledgements for actual NAND writes.
Run both build lists, race, vet, tidy, 386, guided inputs and clean
controls for skipping the bank and checkpoint checksum checks.

The next step compares admitted candidates and replays selected
suffix records. This reader issues no writes and never examines a
different bank.
