# Storage LevelDB Recovered Point

This package composes snapshot lookup over recovered WAL runs with the checked
manifest-version table traversal. WAL visibility is consulted first. A visible
WAL value or deletion wins immediately. A complete WAL miss delegates to the
table callback in LevelDB's selected-file order.

```go
result, err := storageleveldbrecoveredpoint.Lookup(recovered, readTable, userKey, snapshot)
if err != nil {
    return err
}
switch result.Source {
case storageleveldbrecoveredpoint.SourceWAL:
    use(result.Point)
case storageleveldbrecoveredpoint.SourceTable:
    use(result.Point)
case storageleveldbrecoveredpoint.SourceNone:
    // The snapshot has no visible value or deletion.
}
```

`FileNumber` is the winning WAL number or table file number. `Point.Kind`
distinguishes a hit when the winning table file number is zero. Results are
zero on errors and on a complete miss. The recovered input is borrowed for the
call, and the caller remains responsible for the table reader's ownership and
concurrency behavior.

Run `sh BUILD` and `sh BUILD_windows` for package checks. The guided fuzz and
named mutation controls are:

```sh
go test -run=^$ -fuzz=FuzzLookupMatchesFoldedWALAndTableFallback -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```

`LookupWithActive` applies the same ordering to older WAL runs at a frozen
snapshot and one already-qualified active WAL result. A winning active or
older WAL point suppresses table I/O; only a complete WAL miss calls the table
resolver with the frozen snapshot.
