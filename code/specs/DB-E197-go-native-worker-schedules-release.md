# DB-E197 — Release Go worker schedules and parallel execution

Publish the small Go packages used to verify real concurrent storage
callers. The schedule model produces replayable turns. A separate
runner executes worker batches with actual overlapping callbacks.
[Schedule state](DB14a-go-deterministic-schedule-state.md) ·
[Replay](DB14b-go-deterministic-schedule-replay.md) ·
[Scheduled workers](DB14c1-go-scheduled-worker-execution.md) ·
[Parallel workers](DB14c2-go-parallel-worker-execution.md)

| Package | Reviewed source | Checks to repeat |
|---|---|---|
| `storage-schedule-state` | `07a6ea9feeb` | Task transitions, yields, cancellation and detached state |
| `storage-schedule-replay` | `be04f0bb290` | Each replay outcome, attempt order and the turn limit |
| `storage-scheduled-workers` | `76894e13634` | Distinct workers, admitted replay order, failure receipts and joining |
| `storage-parallel-workers` | `b03a43bb63e` | Real overlap, input-ordered results, cancellation and synchronized updates |

Compose the exact scopes from fetched main. Verify both native command
lists, race, vet, offline module closure, Linux/386 execution and Windows
compilation. Run the guided targets and named mutation controls. Compare
the emitted dependency graph and recipes with the baseline, confirm
this scope adds only the four modules, and verify repository metadata.
Verify native CI selected each package before authorizing the merge.
