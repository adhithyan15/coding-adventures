# DB12d6c9d — Initialize the first banked WAL epoch

Begin with empty checkpoint, log, data and frontier reservations.
Publish the first Resetting checkpoint, acknowledge every baseline
frontier copy, then publish Ready. Repeat from durable bytes after
an interrupted operation.
[First Resetting checkpoint](DB12d6c9c-go-first-resetting-checkpoint.md) · [Bank preparation](DB12d6c9a-go-resetting-frontier-banks.md)

Add Go `storage-wal-frontier-initialize`.

```go
type Report struct {
    Resetting storagewalcheckpointpublication.Receipt
    Prepared  storagewalfrontierresetting.Report
    Ready     storagewalcheckpointpublication.Receipt
}

func Initialize(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (Report, error)
```

The caller holds an exclusive stable interval on a durable device with
no unrelated pending writes. Validate all four layouts with
`storagewalfrontiercapture.ValidateBank`. Read the raw checkpoint
pages through `ReadPages`, then inspect both slots in physical order.
Return the first lower error and a zero report on admission refusal.

Use these admitted bootstrap states:

- With slot zero vacant or staged and slot one vacant, verify the
  entire frontier reservation is zero. Read its physical blocks in
  ascending order. Preserve lower read errors and the established
  block width error. Refuse nonzero bytes with `ErrInitialFrontierNonempty`.
  Call `InitializeResetting` for its empty log and data checks and
  guarded publication. Retain its receipt even on effect failure.
- With an exact `Resetting, Epoch 1, PreviousLSN 0` in slot zero and
  slot one vacant or staged, continue directly to preparation. Slot
  zero already authorizes completing all four baseline frontier copies.
  The `Resetting` receipt stays zero because this call resumes at
  preparation.
- With that Resetting record in slot zero and exact `Ready, Epoch 1,
  PreviousLSN 0` in slot one, return a confirmed already-current Ready
  receipt for slot one. This retry reads only the checkpoint and
  preserves any progress made after its initial Ready publication.
- Refuse any other admitted pair with the existing
  `storagewalcheckpointpublication.ErrCheckpointOccupied`.

Call `Prepare` under the selected Resetting record. After all four
barriers acknowledge, publish `Ready, Epoch 1, PreviousLSN 0` in the
alternate slot. Preserve each attempted receipt and return its exact
lower error before starting any later stage. Repeat from a fresh
durable view after the first interrupted write or barrier.

Verify exact whole images and receipts across all actual HDD cuts in
the initial Resetting publication, each bank and the final Ready
publication. Cover dirty and wrong-width preflight blocks, unexpected
checkpoint authority, a second interrupted retry, lost Ready
acknowledgement and a successful first durable transaction. Run both
build lists, race, vet, tidy, 386, guided inputs and named controls
for overwriting a nonempty initial frontier or publishing Ready before
preparation succeeds.
