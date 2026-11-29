# DB13e4b3c1 — Admit the durability boundary for page reuse

A retired page becomes eligible for clearing only after checkpoint
advance has removed the epoch that can replay its old images. Admit
the durable epoch and exact ownership generation before preparing
later effects.
[Page lifecycle](DB13e4b3b1-go-storage-page-lifecycle.md) · [Owned retirement](DB13e4b3b3b3c-go-bplus-owned-retirement-commit.md)

Add the Go package `storage-page-reuse-boundary`.

```go
func Prepare(current storagepagelifecycle.State, expectedGeneration uint64, checkpoint storagewalcheckpointrecord.Record) (storagepagelifecycle.State, error)
```

Use the page lifecycle's `MakeReusable` admission with the requested
generation. Preserve its exact refusal and zero result first. Validate
the checkpoint record by its admitted codec and preserve its exact
error. Require Ready and return `ErrCheckpointResetting` otherwise.
Require a newer Ready epoch than the retirement, with `ErrRetirementEpoch`
on refusal.

When the Ready epoch immediately follows the retirement epoch,
its recorded previous WAL boundary must reach the retirement
commit rank. Use `ErrRetirementRank` for an insufficient boundary.
For later Ready epochs the selected record's previous boundary
describes the intervening WAL epoch. The retired generation was
durably installed in the retirement epoch and the intervening
checkpoint advances are part of the admitted device history.
Return the detached lifecycle result with a zero epoch and commit rank
after every check succeeds. This result authorizes later preflight.
Physical zeroing, live-tree and current-WAL fences, reader lifetimes
and ownership publication have their own contracts.

Cross lifecycle phases, generations, checkpoint phases, finite and
portable-edge epochs, each side of the required previous rank, and
multi-epoch advancement. Compare a bounded independent oracle and
include exact error precedence at overlapping invalid inputs and
the numeric ceilings. Run both command lists, race, vet, tidy, 386,
guided inputs and clean controls for allowing the same epoch or
ignoring the immediate previous boundary.
