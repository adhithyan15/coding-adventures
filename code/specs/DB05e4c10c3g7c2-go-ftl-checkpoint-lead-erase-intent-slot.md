# DB05e4c10c3g7c2 — Commit a checkpoint lead erase intent to one NAND page

Use the shared metadata-slot terminal marker for the FTLR frame. The page
program model writes the marker after every frame byte. A power cut may
consume a slot while its record remains uncommitted.
[Intent frame](DB05e4c10c3g7c1-go-ftl-checkpoint-lead-erase-intent-frame.md)

## Native boundary

Add `ftl-checkpoint-lead-erase-intent-slot` using the intent codec,
`ftl-mapping-record-page.InspectEnvelope`, and `nand-page-program-cuts`.

```go
const SlotSize = ftlcheckpointleaderaseintentrecord.FrameSize + 1

func EncodeSlot(record ftlcheckpointleaderaseintentrecord.Record) ([SlotSize]byte, error)
func Program(before nandpageprogramcuts.PageState, record ftlcheckpointleaderaseintentrecord.Record, cut nandpageprogramcuts.Cut) (nandpageprogramcuts.Outcome, error)
func Inspect(page nandpageprogramcuts.PageState) (ftlcheckpointleaderaseintentrecord.Record, ftlmappingrecordpage.SlotState, error)
```

`EncodeSlot` returns the canonical frame at bytes 0–51 and commit marker `00`
at byte 52. A codec refusal returns a zero slot and the same error. `Program`
first encodes the slot. On an encoding refusal it returns the zero outcome
and exact codec error. Otherwise it returns the exact lower outcome and
error from `Apply(SlotSize, before, slot[:], cut)`.

`Inspect` calls the common physical envelope inspector first. It propagates
its exact errors and returns the zero record on an erased or spent page.
On a committed page it decodes exactly one frame. A codec refusal returns
the zero record, zero slot state and the exact error. Success returns an
owned record and `Committed`. A committed FTLM or FTLE page returns the
FTLR codec's exact `ErrMagic`. This interface inspects one physical FTLR
slot. A later selected-bank scanner dispatches all admitted record families.

| Program cut on a blank slot | Lower durability and acknowledgement | Inspect |
|---|---|---|
| BeforeAccept | No change and false acknowledgement | Erased |
| AfterPrefix(k), k from 0 through 52 | First k bytes attempted, programmed marker set, terminal byte still `ff`, false acknowledgement | Spent |
| AfterMedia | All 53 bytes durable, programmed marker set, false acknowledgement | Committed |
| Complete | All 53 bytes durable, programmed marker set, true acknowledgement | Committed |

The lower model owns raw page validation, write-once behavior and cut
validation. A later publisher binds the selected suffix coordinate and
confirms mixed sequence. A later binder verifies physical erase authority.

## Evidence

Use independent byte and marker expectations for every cut in the table
and the extreme FTLR values. Compare bytes, programmed flags,
acknowledgement, codec field identity, ownership, and unchanged input.
Exercise retry on physically consumed slots, malformed page shapes and
markers, already-committed pages, invalid cuts, and error precedence.
Use committed FTLR with valid envelope but malformed frame and legacy
committed FTLE and FTLM records. Pin controls for an early commit byte,
ignoring envelope classification, and inventing an acknowledgement.
Run both build recipes, native race and vet, offline tidy, 100,000 guided
inputs, Linux/386 execution, and Windows AMD64 compilation.
