# DB05e4c9c — Mount one checkpoint and replay its mapping suffix

Select the durable NAND checkpoint bank, restore its mixed-record
cursor and replay the accepted part of that bank's later log.
Retain the block owners needed by the next physical admission.
[Bank selection](DB05e4c7-go-ftl-select-checkpoint-bank.md) · [Suffix scan](DB05e4c9b-go-ftl-checkpoint-suffix-scan.md) · [Mapping replay](DB05e4b3-go-replay-ftl-mapping-suffix.md)

Add Go `ftl-checkpoint-bank-mount`.

```go
type State struct {
    Authority                   authority.Record
    LogicalPages, PhysicalPages int64
    Cursor                      replay.Cursor
    Owners                      []replayowners.Owner
    Next                        layout.Slot
    HasNext                     bool
}
func Mount(plan layout.Layout, read bankreader.ReadPage) (State, error)
```

Select the checkpoint through the existing bank selector. Restore
its exact last observation through RestoreCheckpoint when present.
Use a zero replay cursor for an empty checkpoint history. Scan
the selected bank's suffix with that cursor and the authority's
checkpoint length. The other bank's suffix is outside the scan.

Project only newly accepted mapping records, in their admitted
physical order. Erase intents advance the mixed cursor and remain
available as that cursor's exact retry identity. Replay the mapping
projection from the checkpoint's owner array and mixed watermark
using ReplayMappingSuffix. Return its detached owners, the restored
geometry, the selected authority and the post-suffix cursor and
next coordinate. Preserve the exact lower error and return a zero
State on every refusal.

Use actual protected NAND fragments, authority pages and mixed
suffix records. Cross an absent bank, two valid generations, an
erased or spent tail, exact duplicates from the checkpoint boundary,
loss, republish, an invalid owner transition and faults at every
selected coordinate. Use an independent serial owner model and
compare ordered reads and checkpoint cursors. Verify a fault in the
other bank's suffix stays outside the read trace. Run both lists,
race, vet, tidy, 386, guided tests and clean controls for dropping
an accepted mapping and reading the other bank's suffix.

A later admission step checks the selected owners against current
data pages and reclamation state before serving host operations.
