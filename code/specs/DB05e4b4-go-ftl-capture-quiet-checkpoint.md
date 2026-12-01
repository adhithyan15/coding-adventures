# DB05e4b4 — Capture checkpoint state after erase work settles

The first compact FTL checkpoint preserves current owners and the
mixed metadata watermark. A data erase may still need authority from
the old window. Qualify that boundary from the same physical capture
used to recover the current page map.
[Physical checkpoint audit](DB05e4a-go-ftl-metadata-checkpoint-audit.md) · [Settled recovery](DB05e3b3h3d2b2-ftl-prepare-settled-map.md) · [Owner suffix replay](DB05e4b3-go-replay-ftl-mapping-suffix.md)

Extend Go `ftl-metadata-device` with a pure capture operation.

```go
type CheckpointState struct {
    Owners []ftlmappingreplayowners.Owner
    HasLast bool
    Last ftlmetadatarecordslot.Observation
}

func CaptureQuietCheckpoint(
    media ftlnandrelocation.MediaObservation,
    layout ftlmetadatalayout.Layout,
    profile nandinservicereadfaults.Profile,
) (CheckpointState, error)
```

Admit the raw capture through the same checks as
`PrepareCapturedRecovery`. Reuse the admitted owner projection and
mixed window from that calculation. Keep its public API and errors.
Return a zero checkpoint for the first lower refusal. Specifically,
an unreadable current owner still needs a durable disposition, and
an interrupted erase with missing or ambiguous authority still
refuses at the usual recovery check.

After recovery qualification, check blocks in ascending physical
order. Refuse an incomplete erase with `ErrCheckpointUnsettledErase`.
Refuse a committed intent whose target matches that block's current
completed-erase generation with the same error. Such an intent may
still be needed before the block's erase starts. An older generation's
record can be reclaimed and a last record from that generation still
supplies the exact last-frame identity. The quiescent profile leaves
in-flight erase authority in the old durable window until it settles.

Return the qualified current owners in ascending logical order with
their original publication ranks and erase generations. `HasLast`
reports whether the admitted window contains a committed record after
duplicate removal. Copy its last canonical observation without
physical slot provenance into `Last`. When no record was accepted
`Last` is zero. Each returned array is detached from the inputs.

Compare exact captures after mapping replacement, loss, spent slots,
duplicate retries, unowned programs and erases completed with a lost
acknowledgement. Exercise empty media and an all-spent window. Cross a
current intent before its erase starts, a bound interrupted erase,
a completed erase with an obsolete intent, and an unreadable owner.
Resume the resulting watermark and owner history using the admitted
lower helpers. Match full replay after later mappings. Run both build
lists, race, vet, tidy, 386, guided inputs and named controls for
discarding current erase authority and selecting the last mapping
instead of the last mixed record.
