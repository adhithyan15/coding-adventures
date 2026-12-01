# DB05e4c10c3g7c3b — Observe three metadata record families in one NAND slot

Observe an erased, spent, or committed physical metadata slot. A
committed frame identifies a mapping update, a data erase intent, or a
checkpoint-lead erase intent. Preserve the entire 52-byte committed frame
for the later mixed cursor and preserve the decoded role evidence.
[Checkpoint-lead slot](DB05e4c10c3g7c2-go-ftl-checkpoint-lead-erase-intent-slot.md)

## Native boundary

Add `ftl-checkpoint-suffix-record-slot` as an opt-in observer.

```go
type Family uint8
const (
    NoRecord Family = iota
    Mapping
    DataEraseIntent
    LeadEraseIntent
)

type Observation struct {
    State ftlmappingrecordpage.SlotState
    Family Family
    Frame [52]byte
    Mapping ftlmappingrecord.Record
    EraseIntent ftleraseroleevidence.RetainedIntent
    LeadIntent ftlcheckpointleaderaseintentrecord.Record
}

func Inspect(page nandpageprogramcuts.PageState) (Observation, error)
```

Start with the existing `ftl-metadata-record-slot.Inspect`. For a successful
erased or spent slot preserve its state and return empty record fields.
For a successful committed slot preserve its decoded mapping or data
intent. If the legacy inspector returns exact `ErrUnknownFamily` for a
committed page whose frame starts with `FTLR`, call the existing
checkpoint-lead intent slot inspector. The legacy error establishes the
committed envelope and valid page width before the prefix check. Forward
every other legacy error and any exact FTLR codec refusal with a zero
observation.

On committed success set the matching family and decoded field and copy
the exact 52 frame bytes before returning. Keep every other decoded field
zero. The result owns its frame and both variants' retained role masks.
An erased or spent page has `NoRecord` and a zero frame. The existing
legacy observer keeps its public contract. The later suffix scanner establishes
physical append position and calls the mixed-rank transition only for
the validated committed frame.

## Evidence

Compare erased, spent, and every family against real lower page programs
and independent expectations. Include full known FTLM, FTLE, and FTLR
frames, corrupt family/codec/marker intersections, exact refusals, and a
committed unknown prefix other than FTLR. Exercise every terminal byte,
both raw programmed flags, exact canonical bytes, lower legacy parity,
and detachment across reused page buffers and role masks. Keep controls
for dispatching a spent FTLR and losing part of the canonical frame.
Run both native recipes, offline tidy, native race and vet, 100,000
guided inputs, Linux/386 execution, and Windows AMD64 compilation.
