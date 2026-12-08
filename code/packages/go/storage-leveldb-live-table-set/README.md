# storage-leveldb-live-table-set

This package holds an ordered collection of manifest-bound LevelDB table
owners. `Open` verifies and opens every catalog binding once. `Lookup` routes a
file-version point query to the matching held table after checking its number
and declared size. `Add` verifies and adopts one additional positive unique
number without holding the set lock during file reads. New admissions are
appended in admission order, so `Close` continues to release owners in reverse
admission order even when file numbers arrive out of order.

```go
set, err := storageleveldblivetableset.Open(directory, catalogTables)
if err != nil {
    return err
}
defer set.Close()

point, err := set.Lookup(metadata, []byte("account/7"), snapshot)
err = set.Add(directory, newTable)

candidate, err := set.Prepare(directory, newTable)
if err != nil {
    return err
}
if err := set.Install(candidate); err != nil {
    _ = candidate.Abort() // call after leaving the publication lock
    return err
}
```

`Prepare` performs all file I/O and verification while the candidate remains
invisible to lookups. `Install` checks and adopts it using in-memory state
only, so it is safe under an engine publication lock. A refused install leaves
the candidate caller-owned; `Abort` closes it exactly once. Candidates are
bound to the set that prepared them, and copied candidate values share the
same install-or-abort state. `Add` is the convenience path that prepares,
installs, and aborts on refusal.

The directory is borrowed during `Open` and `Add`. The set owns each admitted
table file. Copies of a set share the same admission gate and close result.
Concurrent lookups and additions are supported. `Close` excludes new lookups
and additions, waits for admitted lookups, then closes all owners in reverse
admission order. A zero set is closed, while an empty successfully opened set
is valid and closes cleanly.

Run `sh BUILD` for native tests, coverage, race detection, vet, fuzz, and
mutation checks. Run `sh BUILD_windows` for the portable Windows checks.
