# DB05e4c10c3g7c3c — Admit validated frames through the physical append prefix

Apply the existing physical append-prefix transition to a validated
committed frame and to erased and spent slots. The physical slot determines
whether the replay cursor may advance. A spent slot consumes a physical
position and leaves the mixed rank unchanged.
[Validated mixed order](DB05e4c10c3g7c3a-go-ftl-validated-mixed-frame-order.md)

## Native boundary

Add one entry point to `ftl-metadata-append-prefix`.

```go
func AdmitValidatedFrame(before Progress, state ftlmappingrecordpage.SlotState, frame [52]byte) (Progress, Outcome, error)
```

The caller supplies a classified slot state. For a committed state it
owns proof of a valid canonical family frame and committed provenance.
The bytes are ignored for erased and spent slot states. The first erased
slot sets `SeenErased` and returns `FirstErased`. Every subsequent erased
slot returns `ErasedTail`. A spent slot before the first erased position
returns `Spent`. Spent and committed states after the first erased
position return the existing `ErrAppendPosition`. Unknown physical states
return the existing `ErrSlotState`.

For committed state while the prefix is open, call
`ftlmetadatareplayorder.AdmitValidatedFrame`. Preserve its exact refusal.
On `Accepted` advance the cursor and return append `Accepted`. On
`Duplicate` preserve the cursor and return append `Duplicate`. Every
refusal returns the input `Progress` and zero outcome. Physical refusal
precedes rank validation. The existing typed `Admit` keeps its public API,
legacy codec checks and exact lower errors. Share the physical transition
between both paths. Build recipes and module requirements stay intact.

## Evidence

Compare old typed and new validated-frame calls on admitted FTLM and FTLE.
Use full pinned FTLR bytes in the new path. Exhaustively cross short
physical histories of erased, spent, first and duplicate committed
records, gap, conflict, and invalid states over an independent model.
Include zero rank at both open and closed positions, state/rank refusal
precedence, cursor detachment and maximum rank. Confirm stable physical
position on every refusal. Keep named controls for accepting a committed
frame after an erased slot and advancing sequence on a spent slot.
Run both recipes, offline tidy, native race/vet, 100,000 guided inputs,
Linux/386 execution and Windows AMD64 compilation. Verify unchanged
build graph and the exact affected consumer closure.
