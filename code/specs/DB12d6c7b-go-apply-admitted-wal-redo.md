# DB12d6c7b — Apply a captured redo plan

Replay the images already admitted by frontier recovery. Keep one
physical replay implementation and preserve the legacy record-based
entry point.
[Ready frontier admission](DB12d6c6c-go-wal-frontier-admission.md) · [Redo refusal position](DB12d6c6b-go-wal-redo-refusal-position.md)

Extend the Go package `storage-wal-redo-apply`.

```go
func ApplyPlan(device blockdevicecontract.Device, layout storagepagelayout.Layout, writes []storagewalredoplan.RedoWrite) (Receipt, error)
```

The caller supplies the admitted, ordered image plan and holds it
stable along with the device view. Open the pager first and preserve
its error. Before writing, visit the supplied images in order and
require each record to be a page image, with the existing
`storagewalredoplan.ErrRecordKind` for a refusal. Then admit its
page ID through the layout and require the exact page image width
with the existing `storagewalredoplan.ErrImageWidth`. Preserve the
first refusal with a zero receipt.

Apply the plan in its supplied order. Write every complete page and
acknowledge a barrier before the next image. Report the same lower
error and interrupted image or block prefix as the existing replay
entry point. An empty plan returns a successful zero receipt after
pager open, without writing or issuing a barrier.

Reuse a single function for the physical replay loop in both
`Replay` and `ApplyPlan`. Keep the existing `Replay` admission
order and errors. `ApplyPlan` uses the captured images and performs
no reads from WAL or stored data.

Verify whole-page effects and exact receipts across lower refusals
and actual timed HDD cuts. Cross late invalid plan entries with
earlier admitted images and verify no writes on preflight refusal.
Compare both entry points for plans from the existing planner.
Run both lists, race, vet, tidy, 386, guided inputs, and named
controls for writing before complete preflight or skipping a barrier.
