# DB05e3b3h3c4 — Start a data erase with durable authority

A controller must validate its pending intent against current NAND
state immediately before issuing the first target erase. Use the same
device value for the role capture, the installed record read and the
erase transition. This makes the checked value an explicit input to
the transition, including in the presence of retained older values.

Add this Go operation to `ftl-metadata-device`.

```go
func StartDataEraseWithIntent(
    device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    profile nandinservicereadfaults.Profile,
    accepted []ftlmetadatarecordreader.Observation,
    block int64,
    sequence uint64,
    cut ftlnandrelocation.EraseCut,
) (ftlnandrelocation.Device, ftlnandrelocation.EraseReceipt, error)
```

The caller supplies the full retained, sequence-admitted window for
the controller decision. Supply one accepted observation per frame
and omit exact duplicate outcomes. Each observation preserves the
physical provenance from its read. The caller keeps the window and its
masks stable for the call. The [next controller slice](DB00-database-backlog.md)
establishes and retains this window through publication and retry.

1. Apply the existing `EraseDataBlock` data policy in its current
   order. Compose the layout and ledger, check their device geometry,
   check the signed target and refuse an excluded block. Share this
   policy with the existing erase entry point.
2. Capture the target's current pre-erase roles for `sequence`.
   Preserve capture errors, including an incomplete target, no erase
   budget and an invalid sequence.
3. Use [unique selection](DB05e3b3h3b-ftl-select-unique-erase-intent.md)
   with the target captured in step 2. The selector compares the
   target block and completed-erase generation in an admitted window.
   Refuse missing or ambiguous authority before reading a known slot.
4. Reread the selected record using its metadata coordinates and
   [installed slot checks](DB05e3b3g3c-ftl-observe-installed-mixed-record.md).
   Preserve lower errors. If the reread's physical completed-erase
   generation differs from the selected observation's, return
   `ErrIntentMetadataGenerationMismatch` from `ftl-metadata-device`.
   Then use
   [the intent comparison](DB05e3b3h3c3-ftl-match-current-erase-intent.md)
   first against the selected frame and then against the fresh
   capture. This pins both the admitted metadata frame and its
   agreement with the requested target roles.
5. Issue the existing raw erase on the checked device value with the
   supplied cut. Preserve its outcome and errors. A refusal returns
   the original device and zero erase receipt.

A committed after-media record is durable evidence even when its
program acknowledgement was lost. A spent slot cannot authorize
erase. An older record that describes free pages since programmed
with all ones is insufficient even when its target generation
matches. The first-erase operation admits only a complete pre-erase
capture. Recovery of an incomplete target uses the retained-intent
binding path.

Compare exact device snapshots and receipts with an independent
prefix-erase oracle for each supported cut, including zero progress,
a last-page prefix, complete media before acknowledgement and all
lower cut errors. Verify a true installed read followed by an
intervening program, a selected slot replaced by a later metadata
generation with identical frame bytes, a second candidate at the
same target generation, spent and malformed slots, read faults,
retirement and reservation exclusions, and prior devices and masks
retained across calls. Cross errors to pin the stated precedence.
Run both command lists, race, vet, guided histories and mutation
controls for skipping the provenance or fresh-capture comparison.


## Local verification

The implementation is in `ed79d60e2b9`. An independent physical and
page-map model matched 3,726 first-erase cases across every supported
cut, stale-page pattern and independently advanced target and metadata
generations. An additional 13 crossed cases matched the exact refusal,
original device and zero receipt. The independent caller passed race
and vet.

The emitted Linux recipe passed with 96.8% statement coverage, race
and vet. Both command lists ran on Linux, and Go module tidy passed.
The package passed 100,000 guided inputs and mutation controls for
skipping the metadata-generation and current-mask checks. The 6,004
graph rows gained only the three intent dependencies on
`ftl-metadata-device`. The 6,003 emitted recipe rows are byte-identical
to the previous export.
