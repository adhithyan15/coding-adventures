# Changelog

## Unreleased

- Add `OpenWithBudget` to refuse WAL recovery before mutation when bounded admission fails.
- Add a single-WAL writer that recovers its append point, serializes durable batches, and publishes acknowledged values to readers.
- Add `LastSequence` for the acknowledged publication high-water.

- Add `FreezeRuns` to return the recovered prefix and active memtable as separate
  immutable snapshots with their acknowledged sequence cutoff.
