# DB12d6b3b — Reopen a checkpoint with the witnessed WAL format

Capture the durable checkpoint and recover through its selected
phase. A Ready epoch can replay a complete mixed reservation and
recognize one damaged Commit with its surviving adjacent witness.
[Recovery plan](DB12d6b3a-go-wal-witness-recovery-plan.md) · [Legacy reopen](DB12d5-go-wal-reopen.md) · [Witnessed Ready commit](DB12d6b2c4-go-wal-witness-ready-commit.md)

Add the Go package `storage-wal-witness-reopen`.

```go
type Result struct {
    Observed      storagewalcheckpointrecord.Record
    Ready         storagewalcheckpointrecord.Record
    Replay        storagewalrecovery.Result
    Reconstructed storagewalrecord.Record
    Resume        storagewalcheckpointadvance.Report
}

func Reopen(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout) (Result, error)
```

Use a stable exclusive restart interval across every operation.
Capture and select the checkpoint using the existing package. A
checkpoint refusal returns a zero result and the lower error.

For Ready, capture the raw log reservation once. Admit its whole
physical sequence and preflight redo with the witnessed recovery
planner. Preserve the selected checkpoint and exact capture or
admission error. On successful admission, retain any reconstructed
Commit and replay the admitted ordinary records with the existing
redo application. Preserve the exact replay receipt and error.
Successful replay sets both Ready and Replay.LastLSN. A replay
refusal leaves those two fields zero. Log and checkpoint bytes
stay unchanged through every Ready decision.

For Resetting, call the existing checkpoint advance with the
selected epoch and retain its report. That path completes the
already authorized clear without replay. Success reports the same
epoch and previous rank in Ready, and refusal leaves Ready zero.

Compare the same damaged commit image with and without its adjacent
publication. Verify that the documented single-page model permits
redo only with the surviving correct witness. Include the fully
valid image and valid unwitnessed commits. Check every write and
barrier refusal with exact receipts. After each physical crash cut,
reopen twice and compare the whole device image and original ranks.
Also test the legacy Resetting continuation with mixed old log
bytes. Run native lists, race, vet, tidy, 386, guided inputs and clean
controls for replay before complete admission and for lost receipts.

A separate checkpoint-advance item qualifies starting a new epoch
from a witnessed Ready log. Ready recovery preserves the original
physical WAL and its damage; the normal append path keeps requiring
a clean reservation.
