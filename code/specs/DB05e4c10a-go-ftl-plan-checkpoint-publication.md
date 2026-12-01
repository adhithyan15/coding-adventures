# DB05e4c10a — Plan one NAND checkpoint bank publication

Fit a complete checkpoint and its future suffix into one bank.
Prepare guarded writes in physical order so durable authority
follows every snapshot fragment.
[Bank capacity](DB05e4c1-go-ftl-checkpoint-bank-capacity.md) · [Checkpoint frame](DB05e4b5-go-ftl-checkpoint-frame.md) · [Guarded authority](DB05e4c5-go-ftl-checkpoint-authority-page.md)

Add Go `ftl-checkpoint-bank-publication-plan`.

```go
type Write struct {
    Slot    layout.Slot
    Payload [53]byte
}
type Plan struct {
    Writes []Write
    Suffix []layout.Slot
}
func Compose(area layout.Layout, bank layout.Bank, generation uint64,
    snapshot checkpoint.Record, suffixSlots int64) (Plan, error)
```

Encode the full snapshot through the FTLC codec. Reserve its exact
frame length, authority and requested suffix slots in that bank.
Use the existing guarded fragment packer and its ascending order.

Use zero as the mixed watermark for an empty snapshot. When the
snapshot retains a last record, restore it through the mixed replay
cursor and read its exact sequence. Build FTCA from the planned
bank, caller's generation, sequence, exact frame length and the
FTLC checksum stored at the end of the frame. Apply the guarded
authority encoder as the final write in the plan.

Preserve the first lower error and return the exact zero plan on
refusal. Admission follows snapshot, reservation, fragment packing,
cursor restore and authority encoding. Keep returned payloads and
suffix coordinates detached. The caller will use the suffix slots
to verify adequate erased capacity before publication.

Compare physical coordinates and bytes against independent layouts,
both canonical frame models and actual NAND program transitions.
Include maximum checkpoints, exact fit, expected suffix occupancy,
invalid bank and generation, malformed snapshot, and the two
mixed-record families. Use same-width FTLC snapshots with different
known trailers to check exact binding. Include a pair of equal trailers
arising from valid nested CRCs and verify the same binding for both.
Run both lists, race, vet, tidy, 386, guided inputs and clean controls
for putting authority first and binding a checksum over the full FTLC
frame.
