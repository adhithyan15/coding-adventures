# DB05e3b3h3c5a — Read the installed append-only metadata window

Construct the complete accepted window used by
[the fenced erase](DB05e3b3h3c4-ftl-start-fenced-data-erase.md).
This profile begins at sequence one and scans the installed metadata
reservation before checkpointing or slot reclamation. The producer
uses reserved blocks in ascending physical order and fills their pages
in ascending order. A spent slot consumes its position.

Add the operation and values to Go `ftl-metadata-device`.

```go
type MetadataSlotAddress struct {
    Block int64
    Page  int64
}

type MetadataAppendWindow struct {
    Accepted []ftlmetadatarecordreader.Observation
    Cursor   ftlmetadatareplayorder.Cursor
    Next     MetadataSlotAddress
    HasNext  bool
}

func ReadAppendOnlyMetadataWindow(
    device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    profile nandinservicereadfaults.Profile,
) (MetadataAppendWindow, error)
```

Qualify the installed metadata reservation and enumerate its physical
slots in ascending block and page order. Use the
[installed mixed-record reader](DB05e3b3g3c-ftl-observe-installed-mixed-record.md)
for its exact readability, media and frame decisions. Read and
interpret each slot before advancing to the next. Return the first
refusal in physical order with a zero window and the exact error.
An otherwise valid window requires reading the entire erased suffix,
including its later blocks.

Start with the zero [mixed cursor](DB05e3b3h1-ftl-mixed-record-sequence.md).
Skip spent slots with no cursor movement. Apply sequence admission to
each committed record in the consumed prefix. Append the detached
observation on `Accepted`. An exact `Duplicate` consumes its physical
slot and adds no entry. Preserve lower sequence errors. Retain
the first erased address as `Next` and set `HasNext`. When a spent
or committed slot follows an erased one, return
`ErrMetadataSlotAfterErased` before replaying that slot. If every
slot is consumed, return `HasNext == false` and a zero address.
The window owns its accepted observations and masks.

Check blank and full reservations, several reserved blocks separated
by data blocks, spent prefixes, successful after-media commits with
lost acknowledgement, and exact duplicates across a block boundary.
Compare against a separate ordered scan model. Pin read, gap and
sequence error precedence, including an unreadable suffix and a
late refusal following accepted records. Verify zero refused windows
and retained prior devices and masks. Pass a window built from real
media to the fenced erase. Run coverage, race, vet, bounded guided
inputs and mutation controls for early stop at an erased slot,
admitting a hole and counting a duplicate as a distinct candidate.

The publisher will use `Next` for a new intent and the accepted
window to detect prior authority. Checkpointed sequence starts and
metadata compaction have separate contracts.


## Local verification

The implementation is in `aca41a5c8f9`. An independent model matched
16,384 physical windows over two separated metadata blocks and
four read-fault profiles. It accepted 181 windows, matched 16,203
exact refusals and checked 182 detached masks. The caller passed
race and vet.

The emitted Linux recipe passed at 96.8% statement coverage,
with race and vet. Both command lists ran on Linux, and module tidy
passed. The package passed 100,000 guided inputs and all 29 mutation
controls, including three for the window. The 6,004 build graph rows
gained only one replay-order dependency, and all 6,003 recipe rows
were byte-identical to the previous export.
