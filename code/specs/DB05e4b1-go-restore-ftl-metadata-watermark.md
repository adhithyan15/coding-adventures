# DB05e4b1 — Restore a mixed metadata replay watermark

Restore the accepted sequence and exact last record from an admitted
checkpoint. Continue mixed mapping and erase-intent replay from that
boundary, including a duplicate of the last durable record.
[Metadata checkpoint audit](DB05e4a-go-ftl-metadata-checkpoint-audit.md) · [Mixed record sequence](DB05e3b3h1-ftl-mixed-record-sequence.md)

Extend Go `ftl-metadata-replay-order`.

```go
func RestoreCheckpoint(last ftlmetadatarecordslot.Observation) (Cursor, error)
```

The caller supplies the final committed observation from an admitted
checkpoint. Apply the same slot-shape and record-codec validation as
`Admit`, preserving the first exact error and returning a zero cursor
on refusal. Use the established canonical frame and sequence for the
restored cursor. Retain owned frame bytes so changes to the caller's
erase-intent mask cannot affect later duplicate recognition.

For an empty checkpoint, use the existing zero cursor directly. A
zero observation supplied to `RestoreCheckpoint` returns `ErrShape`.
A restored cursor
accepts the next sequence through the established `Admit` path. An
identical frame at its current sequence is a duplicate. A different
frame at that sequence returns `ErrConflict`. Preserve the existing
older-sequence, gap and ceiling admission behavior. Keep the original
empty-cursor rule for a fresh replay.

Compare the restored cursor with uninterrupted replay for mixed
mapping and intent windows. Cross mapping publication, durable loss,
intent masks, last-frame identity, nonzero midstream rank, sequence
limits and malformed committed observations. Verify the next append
against the same ordered state, all existing tests, both build lists,
race, vet, tidy, 386, guided inputs and controls for losing exact frame
identity or restoring one sequence too early.
