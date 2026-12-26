### Added

- A runner pool fake: a job may wait for a runner, or never get one.
  `timeout-minutes` does not bound that wait; the 35-day run limit does.
- Job-level `concurrency`.
- "Re-run all jobs", `github.run_attempt`, the 30-day and 50-re-run limits, and
  the two guard script shapes that refuse re-runs.
- `cdcl.CdclSolver`, the adapter for `coding-adventures-sat-solver`, with a
  vacuity check. `Unknown` is never a proof.
- Faults for a starved runner and for re-runs after a failed build or publish.

### Changed

- I5 also covers re-runs; I8 allows 30 minutes of waiting and counts
  cancellation by another app; I9 flags runs that only the 35-day limit ends.
- A full queue is a documented rejection, no longer UNRESOLVED.
- `queue: max` with `cancel-in-progress: true` is a workflow error.
