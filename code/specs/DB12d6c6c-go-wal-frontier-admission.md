# DB12d6c6c — Admit a Ready frontier and its redo plan

Discover the durable checkpoint, select its frontier and validate
every protected WAL record before recovery changes the device.
[Frontier prefix](DB12d6c6a-go-wal-frontier-prefix.md) · [Redo refusal position](DB12d6c6b-go-wal-redo-refusal-position.md)

Add the Go package `storage-wal-frontier-admission`.

```go
type Snapshot struct {
    Checkpoint storagewalcheckpointselection.Selection
    Frontier   storagewalfrontierbankselection.Selection
    Writes     []storagewalredoplan.RedoWrite
}

func Capture(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (Snapshot, error)
```

The caller holds one stable interval on the durable device view.
Validate the four layouts with `storagewalfrontiercapture.ValidateBank`
before reading. Then capture and select the persisted checkpoint with
`storagewalcheckpointcapture.Capture` and preserve its selected slot.
Require a Ready checkpoint. Refuse a selected Resetting record with
`storagewalreadycommit.ErrCheckpointResetting` before reading the banks.

Read and select both frontier banks with `CaptureBank` using the
checkpoint's selected epoch. Then read precisely its protected log
prefix with `storagewalfrontierprefix.Read`. The checkpoint's
`PreviousLSN` describes the prior epoch. Only the selected frontier
rank bounds the current epoch.

Validate the prefix against the data layout with
`storagewalredoplan.PlanWithPosition`. Preserve the first cause and
the exact lower typed position, where supplied. Each refusal returns
a zero snapshot. An admitted zero-rank baseline returns the selected
checkpoint and frontier with no redo writes. Successful nonempty plans
retain commit order and detached page images.

The physical order is checkpoint pages, all four frontier pages, then
the admitted WAL prefix. This operation performs only those reads
and reports authority for a later recovery step, with no block reads
from the data or unprotected WAL regions and no writes or barriers.

Verify each checkpoint orientation, Resetting, valid bank transitions,
stale epochs, a zero-rank baseline and malformed records or transactions
below the frontier. Cross exact physical read and width cuts in each
region, and test a corrupt unread suffix and stored image detachment
after real restart. Run both lists, race, vet, tidy, 386, guided
inputs, and named controls for reading beyond the frontier or skipping
transaction admission.
