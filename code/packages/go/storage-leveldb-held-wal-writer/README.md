# storage-leveldb-held-wal-writer

This package owns one already-open caller-owned LevelDB WAL view, checked
recovery at open, serialized append and sequence assignment, and publication of
acknowledged batches into an active memtable. It keeps the recovered immutable
run as the read fallback and honors tombstones in the active table.

`LastSequence` returns the current acknowledged high-water sequence under a
short publication read lock. `FreezeRuns` captures the immutable recovered WAL
segment and a detached copy of the acknowledged active memtable together with
their `LastSequence` cutoff. It waits for an in-flight physical write to finish,
refuses poisoned writers, and shares the publication read lock with `Get`. It includes the manifest/recovered starting
maximum and advances only after a batch is durably acknowledged and installed;
it remains readable during a pending or failed Sync.

The caller must keep exclusive ownership of the stable file identity and
provide the captured size to `Open`. Reads may continue to see the old state
while an append and its `Sync` are pending. A batch becomes visible only after
its append is durably acknowledged. After an append attempt with uncertain
outcome, the writer is poisoned and requires checked reopen before another
write. A healthy empty batch is a no-op and does not consume a sequence.

`OpenWithBudget` is an opt-in bounded recovery form. It threads the lower
tail-repair operation and exact retained-entry caps through replay. Budget
refusals return no writer and preserve the lower `StageNoEffects` receipt; the
caller keeps ownership of the device. The legacy `Open` path remains
unbounded by these catalog budgets.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the Windows cross-build plan.

The bounded open fuzz target is `FuzzOpenWithBudget`.
