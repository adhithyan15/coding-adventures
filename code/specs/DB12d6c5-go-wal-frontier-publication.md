# DB12d6c5 — Evaluate three-copy WAL frontier publication

The proposed writer below exposes a normal power-cut gap. Interrupt
the second copy after its first new bytes persist. The first and
third copies can be valid and disagree while the second is torn, so
the exact selector refuses. The next [banked design](DB12d6c5a-go-wal-frontier-bank-selection.md)
retains one full bank throughout ordinary publication.

A writer advances the frontier after it has admitted and durably
appended the transaction's Commit. Publish matching frontier bytes
in each physical copy before allowing the caller to apply data pages.
[Physical capture](DB12d6c3-go-wal-frontier-capture.md) · [Reconciliation](DB12d6c4-go-wal-frontier-reconcile.md)

Add the Go package `storage-wal-frontier-publication`.

```go
type Report struct {
    Observed        storagewalfrontierquorum.Selection
    Proposed        storagewalfrontierrecord.Record
    ConfirmedCopies int
    Attempted       bool
    LastSlot        int64
    WrittenBlocks   int64
    Published       bool
}

func Publish(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, expected storagewalfrontierrecord.Record, nextCommitLSN uint64) (Report, error)
```

The caller holds one stable serialized interval across checkpoint and
WAL admission, Commit persistence, this publication and any later data
work. The expected record must come from the durable frontier.
The caller admits the requested rank as the Commit of the complete
durable transaction. An interrupted call is resumed through the durable
restart, selection and reconciliation contract.

Use frontier capture in `expected.Epoch` and preserve its exact errors.
Require the selected record to equal `expected` with `ErrFrontierChanged`
and all three matches with `ErrReconcileRequired`. Require that the
generation can advance within the portable ceiling, with
`ErrGenerationExhausted`. Require a strictly higher commit rank within
the portable ceiling, with `ErrCommitLSN`. Apply checks in this order.
Every preflight refusal returns the zero report with no writes or flushes.

Prepare the exact frame for the same epoch, generation advanced by one,
and requested rank. Pad it to the frontier page width with zeros.
Write the complete page to copies 0, 1 and 2 in that order. Flush once
after each page and advance only after that barrier acknowledges.
Preserve the first lower error, attempted slot, its successful block
prefix, and the count of fully acknowledged copies.
Return the observed quorum and proposed record once writing begins.
Set `Published` only after the third barrier acknowledges. This
operation touches only the frontier reservation.

Test prior matching baselines, interior and portable-edge generations,
all rank refusal precedence and an unreconciled minority. On the timed
HDD cover every write prefix and all byte-level barrier cuts in each
copy. Verify exact raw pages, last-attempt receipts and no later copy
after failure. After restart verify whether the old or new quorum can
be selected. Reconcile that quorum while preserving the durable lower
bound. Run both lists, race, vet, tidy, 386, guided inputs and named
controls for publishing with a dissenting prior copy or reporting
success before the third acknowledgement.
