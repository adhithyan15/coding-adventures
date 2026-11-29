# DB12d6c5b — Capture four physical frontier copies

Use the existing frontier page reader and placement checks for the
two-bank reservation. Its four pages sit outside the checkpoint,
WAL and data reservations.
[Bank selector](DB12d6c5a-go-wal-frontier-bank-selection.md) · [Physical capture](DB12d6c3-go-wal-frontier-capture.md)

Extend the Go package `storage-wal-frontier-capture` with two entry points.

```go
func ValidateBank(log, data, checkpoint, frontier storagepagelayout.Layout) error
func CaptureBank(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, epoch uint64) (storagewalfrontierbankselection.Selection, error)
```

Preserve the existing `Validate` and `Capture` behavior for the exact
three-copy reservation. The bank methods use the same smallest whole
block width, matching geometry, and disjoint interval checks with
exactly four physical pages. Preserve existing layout, shape, overlap
and device error identities.

Check the requested epoch before validating layouts. Use the bank
selector's epoch error. Read physical pages 0 through 3 in order and
preserve the first physical read or short-width refusal with a zero
selection. Each page starts with one frontier frame. Nonzero trailing
padding renders that copy ineligible. Pass the four candidates in their
original positions to the bank selector. Preserve its exact result and
error. The caller supplies a stable view of durable device bytes.

Cross both bank positions, loss of one complete bank, the ordinary
torn second-copy cut, wrong epoch, nonzero padding, fourth-page-only
overlap and every block read and width refusal. Verify the unchanged
three-copy tests and component claim boundaries. Run both build lists,
race, vet, tidy, 386, guided inputs and named controls for omitting a
fourth-page overlap or letting a padded bank vote. Pin the local bank
selector in the existing frontier reconciliation consumer so its
standalone offline recipe resolves the new transitive import. Verify
both affected dependency rows and all existing recipes.
