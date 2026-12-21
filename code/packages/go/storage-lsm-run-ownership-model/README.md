# storage-lsm-run-ownership-model

This package folds caller-classified temporary-run creation and cleanup
observations into a bounded in-memory model. It is useful for checking
deterministic ownership-state transitions and replaying an admitted transcript
into a fresh model.

The identity is the pair of namespace token and Store-local run ID. The caller
must provide a fresh namespace token for each Store lifetime whenever old
evidence or retries might reappear. The model checks token equality but cannot
prove freshness or identify a physical file.

Copying a `Model` value copies a handle to the same private state; it does not
fork the cursor or records. Serialize calls across all copies. Use `New` for
an independent model, with a fresh namespace token when evidence can cross
Store lifetimes.

`Created`, `NoEffect`, and `Unknown` all consume a contiguous run ID. Unknown
remains unresolved, and a gap is refused without inventing an outcome. Only a
known-created identity accepts cleanup observations. Refused or uncertain
cleanup leaves it pending; an acknowledged cleanup leaves a retained tombstone
so old evidence cannot reuse the ID.

`MaxRecords` bounds retained identities and snapshots. It does not bound how
many cleanup observations the caller submits. A capacity or gap refusal only
describes this model's admission; it does not say whether a physical Store
operation had an effect. The caller must provision enough capacity before
using the model to record physical operations and must bound transcript replay
work. Map lookups and transitions are expected O(1); a create insertion may
trigger map growth. Snapshot sorts and copies in O(n log n) time and O(n)
storage. A `Created` record is evidence only, not a safe-to-delete set, and
original-input retirement remains caller policy.

The package does not store a journal, inspect a directory, call `Remove`,
decide which files are safe to delete, or integrate with an engine. Its state
is evidence only. Durable journal encoding and replay, held-directory identity
binding, bounded inventory, physical cleanup, and publication remain separate
contracts.
