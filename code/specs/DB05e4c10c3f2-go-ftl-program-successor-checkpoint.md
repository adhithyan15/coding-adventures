# DB05e4c10c3f2 — Guard and program a versioned successor checkpoint bank

Publish a version-two authority only after all checkpoint fragments have
acknowledged. Preserve the exact physical effects and error receipts of
the guarded bank publisher.
[Guarded programming](DB05e4c10b-go-ftl-program-checkpoint-bank.md) ·
[Successor publication plan](DB05e4c10c3f1-go-ftl-plan-successor-checkpoint.md)

Extend `ftl-checkpoint-bank-publish`.

```go
func PublishSuccessor(area layout.Layout, bank layout.Bank, generation uint64,
    snapshot checkpoint.Record, suffixSlots int64, predecessor plan.Predecessor,
    read reader.ReadPage, program ProgramPage) (Receipt, error)
```

Call `ComposeSuccessor` before supplying its exact plan to the same
physical preflight and program loop used by `Publish`. As with the
existing API, the caller holds exclusive media access. Check the nil
callbacks after plan admission. Preflight every physical slot of the
target bank, including capacity beyond the requested suffix. Require
erased envelopes and preserve the first protected read or envelope
error. A preflight refusal returns a zero receipt before any program
callback. Program the fragments and authority in exact plan order and
stop at the first refusal or missing acknowledgement, retaining the
lower receipt counts. Keep the version-one `Publish` behavior and
typed errors.

Check actual NAND cuts on fragments and authority, including lost
acknowledgement. The verified predecessor must remain selected unless
the new authority is complete. When authority is durable, the selected
versioned successor carries the planned predecessor evidence. Cross
both orientations, exact preflight read order, first refusal at every
physical position, dirty unused suffix slots, nil callbacks, malformed
predecessor, and read or program error precedence. Run both lists,
race, vet, tidy, 386, guided inputs and controls for skipping a suffix
check or programming authority before the fragment acknowledgements.
Binding the predecessor value and wiring actual controller callbacks
remain the next integration step.
