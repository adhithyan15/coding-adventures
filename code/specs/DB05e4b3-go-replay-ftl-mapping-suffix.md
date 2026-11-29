# DB05e4b3 — Replay later mappings from checkpointed FTL owners

Seed owner replay from a compact checkpoint and apply the mapping
records that follow its mixed metadata sequence. Preserve the original
publication identities so later mappings can name their correct owners.
[Owner projection](DB05e3b3h3d2b1-ftl-replay-mapping-projection.md) · [Checkpoint watermark](DB05e4b1-go-restore-ftl-metadata-watermark.md)

Extend Go `ftl-mapping-replay-owners`.

```go
func ReplayMappingSuffix(logicalCount, physicalCount int64, checkpointSequence uint64, checkpointOwners []Owner, records []ftlmappingrecord.Record) ([]Owner, error)
```

Validate geometry with the same page-map limits as the existing replay
entry point. Check checkpoint owners in input order. Admit only an
in-range logical and physical address, a nonzero publication rank at
or below the checkpoint sequence, and a portable completed-erase
generation. Require logical addresses in strictly increasing order
with `ErrCheckpointOwnerOrder`. Use the existing target-occupied error
for duplicate physical addresses. Use `ErrCheckpointOwnerSequence` for
invalid or repeated publication ranks. Preserve the established address
and erase-count errors. Return no owners on a failed admission.

Apply the existing mapping codec and owner transition rules to each
suffix record. Require strictly increasing sequence ranks above the
checkpoint sequence using `ErrProjectionOrder`. The caller has already
admitted the full mixed suffix and supplies its mapping projection.
Between mapping records, accepted erase intents can occupy sequence
ranks. An already reflected loss leaves its logical address unowned.

Return an independently owned ascending owner list. Compare complete
mixed histories replayed once with the same histories resumed from
each checkpoint boundary. Verify exact rank continuity, valid losses
and republish, escaping geometry, conflicting owner ranks, collisions,
detached inputs and unchanged original projection behavior. Run both
lists, race, vet, tidy, 386, guided inputs and named controls for losing
the prior publication identity or retaining an owner after its loss.
