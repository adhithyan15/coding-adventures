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
```

The directory is borrowed during `Open` and `Add`. The set owns each admitted
table file. Copies of a set share the same admission gate and close result.
Concurrent lookups and additions are supported. `Close` excludes new lookups
and additions, waits for admitted lookups, then closes all owners in reverse
admission order. A zero set is closed, while an empty successfully opened set
is valid and closes cleanly.

Run `sh BUILD` for native tests, coverage, race detection, and vet. Run
`sh BUILD_windows` for the Windows cross-compile.
