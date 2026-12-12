# DB12d6c9a — Prepare new frontier banks under Resetting

Install the zero-rank frontier for the next epoch while its
Resetting checkpoint still governs restart.
[Banked Ready reopen](DB12d6c7c-go-reopen-ready-wal-frontier.md) · [Full log clear](DB12d3b-go-wal-checkpoint-clear.md)

Add the Go package `storage-wal-frontier-resetting`.

```go
type Report struct {
    Checkpoint      storagewalcheckpointselection.Selection
    Attempted       bool
    LastSlot        int64
    WrittenBlocks   int64
    ConfirmedCopies int
    Prepared        bool
}

func Prepare(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, epoch uint64) (Report, error)
```

The caller holds a stable durable device view through epoch
advance, with no unrelated pending device writes. Validate the
requested portable nonzero epoch with the existing Ready epoch
error. Validate the four layouts through the bank capture
contract, then capture the selected checkpoint. Require
Resetting with `storagewalcheckpointclear.ErrCheckpointNotResetting`.
Require its epoch to match the request with the existing
`storagewalreadycommit.ErrCheckpointEpoch`.

Verify the entire log is clear before preparing any copy.
Read each log page in ascending physical order. Refuse a page
with nonzero bytes using `ErrLogNotCleared`. Report this and
any lower page-read refusal as a `storagewalfrontierprefix.SlotError`
with the exact page and cause. Return a zero report and leave
media untouched on preflight refusal.

Encode epoch, generation one and commit rank zero. Zero-pad a
complete frontier page and write slots zero through three in
order, with one acknowledged barrier per completed slot.
Preserve the selected checkpoint and exact partial report on
the first lower error. Set `Prepared` only after all four
barriers acknowledge. The later checkpoint step can then
publish Ready in this epoch.

Existing frontier bytes may contain old or interrupted copies.
Keep Resetting selected across all bank writes and every retry.
The operation changes only the four frontier slots and uses a
full rewrite so a restart can repeat the same preparation.

Verify the ordered checkpoint and log checks, dirty pages,
exact per-slot receipts, and original checkpoint and data bytes.
Restart after every actual timed HDD cut in the bank pages and
retry preparation. Run both lists, race, vet, tidy, 386, guided
inputs and named controls for writing before a clear log or
accepting fewer than four acknowledged copies.
