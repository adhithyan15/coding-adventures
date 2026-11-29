# DB12d6c5c — Publish the next frontier bank by bank

Finish publishing both copies in one bank before starting the
other bank. Carry the admitted commit rank to all four copies
before exposing the publication receipt.
[Bank capture](DB12d6c5b-go-wal-frontier-bank-capture.md) · [Bank reconciliation](DB12d6c5b1-go-wal-frontier-bank-reconciliation.md)

Add the Go package `storage-wal-frontier-bank-publication`.

```go
type Report struct {
    Observed        storagewalfrontierbankselection.Selection
    Proposed        storagewalfrontierrecord.Record
    ConfirmedCopies int
    Attempted       bool
    LastSlot        int64
    WrittenBlocks   int64
    Published       bool
}

func Publish(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, expected storagewalfrontierrecord.Record, nextCommitLSN uint64) (Report, error)
```

The caller holds one stable serialized interval across checkpoint
admission, WAL commit durability, publication and later data work.
The caller supplies a durable device view and has verified that
`nextCommitLSN` names the Commit of the complete durable transaction.

Capture both banks at `expected.Epoch`. Preserve the first capture
error. Require the selected record to equal `expected` with
`ErrFrontierChanged`. Require all four copies to match with
`ErrReconcileRequired`. Require room to increment the portable
generation with `ErrGenerationExhausted`. Finally require a strictly
higher portable commit rank with `ErrCommitLSN`.
All preflight refusals return a zero report before writes or flushes.

Encode the same epoch and next generation with the requested rank.
Zero-pad one complete frontier page. Write slots 0, 1, 2 and 3 in that
order. Flush once after each complete write and advance only after
that barrier acknowledges. Preserve the first lower error, exact
last attempted slot, its written block prefix and the count of
barriers that acknowledged. Include the observed and proposed
records after writing begins. Set `Published` only after the fourth
barrier acknowledges. The caller then has authority to begin replay.

At every ordinary physical cut, restart and select an admitted bank.
A fully published first bank permits recovery of the new rank after
WAL validation and reconciliation. A cut before a full new bank keeps
the previous bank. Reconcile from durable reads before any data effects
or subsequent publication.

Exercise each lower write prefix, every sector and byte-level
barrier cut and a lost acknowledgement after the fourth write.
Check exact raw images, no writes outside frontier pages, no later
slot after a failure and the old or new rank after restart. Cross
stale expected records, unreconciled and near-ceiling states and
competing refusals. Run both lists, race, vet, tidy, 386, guided inputs
and named controls for interleaving the banks or acknowledging after
only one bank.
