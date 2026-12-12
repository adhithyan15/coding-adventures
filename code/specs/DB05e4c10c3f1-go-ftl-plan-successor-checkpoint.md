# DB05e4c10c3f1 — Plan a NAND checkpoint publication with successor authority

Prepare the existing physical write order with a guarded version-two
authority. Preserve the complete FTLC snapshot and suffix geometry.
[Publication plan](DB05e4c10a-go-ftl-plan-checkpoint-publication.md) ·
[Guarded successor authority](DB05e4c10c3b-go-ftl-guard-successor-authority-page.md)

Extend `ftl-checkpoint-bank-publication-plan`.

```go
type Predecessor struct {
    Generation uint64
    LeadErases uint64
}

func ComposeSuccessor(area layout.Layout, bank layout.Bank, generation uint64,
    snapshot checkpoint.Record, suffixSlots int64, predecessor Predecessor) (Plan, error)
```

Share snapshot encoding, exact bank reservation, fragment packing, and
mixed watermark extraction with `Compose`. Build the authority base
fields from the bank, supplied generation, mixed sequence, exact
frame length and FTLC trailer. At the final write, encode it through the
guarded v2 slot encoder with the explicit predecessor generation and
leading erase count. Preserve the lower typed checks, including exact
generation adjacency, portable erase bounds and required v2 fields.
The legacy `Compose` keeps its v1 authority bytes and errors. Changing the
authority version leaves every fragment and suffix coordinate identical.
Make no physical reads or writes. Return a detached plan or zero plan and
the first lower error in the established planning order.

Compare both bank orientations and a range of FTLC lengths and layouts
to independent physical coordinate and byte models. Confirm the changed
authority binds the exact trailer, its predecessor fields, and the
version-two checksum. Exercise a complete NAND replay with cuts at the
authority marker, and require `ReadVersioned` to recognize a successor
after a completed or lost-ack authority write. Check legacy parity and
exact precedence across malformed snapshots, capacity and predecessor
errors. Run both lists, race, vet, tidy, 386, guided inputs and controls
for placing the authority early or losing its predecessor wear binding.
