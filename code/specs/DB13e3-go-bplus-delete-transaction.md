# DB13e3 — Commit one routed B+ leaf deletion through the WAL

Use the captured delete plan to produce one redo image in the current
Ready epoch. A lookup for an absent key emits no WAL transaction.
[Routed plan](DB13e2-go-bplus-path-delete-plan.md) · [Ready commit](DB12d4-go-wal-ready-commit.md) · [Recovery](DB12d5-go-wal-reopen.md)

Add the Go package `storage-bplus-delete-transaction`.

```go
type Result struct {
    PlannedRemoval bool
    Commit         storagewalreadycommit.Result
}

func Delete(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch, txID uint64, catalogID int64, key []byte) (Result, error)
```

Capture the catalog route to the key through page I/O, then admit the
captured delete plan. Preserve the first exact refusal and return the
zero result. A valid miss returns the zero result without writes or
flushes. It carries no epoch authorization or commit receipt. A vacant
catalog preserves the capture contract's typed error.

For a planned removal pass the plan's sole image unchanged to Ready
commit with the supplied epoch and transaction ID. Return
`PlannedRemoval` with the exact lower receipt and error. The flag
records a proposed edit. Use the lower receipt to determine acknowledged
completion. When effects are uncertain, reopen the durable image before
observing the key. The caller supplies a serialized device interval and
keeps the query bytes stable.

Test delete from a root leaf and a deeper tree, exact lower separator
matches, missing and corrupt paths, a stale Ready epoch and Resetting.
Compare exact no-op I/O and read effects. For a committed removal,
interrupt each write and barrier, reopen and check full tree structure,
point lookup, leaf order, and all data and checkpoint bytes. Retain
existing typed refusal before replay on damaged WAL tails. Run both
build lists, race, vet, guided inputs and clean controls for publishing
an image on a miss or dropping the leaf edit from the WAL.

## Local validation

Commit `10c0c47b7da` matched 108 independent interruptions before
and after every write and barrier in a split-tree deletion. The
reopened image matched every data and checkpoint byte, the whole
tree structure, point lookup and ordered scan. The retained suite
covered a separate set of 232 interruptions and checked typed
refusal for a malformed captured range, stale epoch and Resetting.

Both lists reached 100% statement coverage on Linux. Race, vet,
tidy, emulated Linux/386, 100,000 guided inputs and both named
mutation controls passed. Graph discovery added only the package
and its 41 expected dependency edges.
