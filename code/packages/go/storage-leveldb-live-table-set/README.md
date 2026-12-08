# storage-leveldb-live-table-set

This package holds an ordered collection of manifest-bound LevelDB table
owners. `Open` verifies and opens every catalog binding once. `Lookup` routes a
file-version point query to the matching held table after checking its number
and declared size. No directory lookup is repeated after admission.

```go
set, err := storageleveldblivetableset.Open(directory, catalogTables)
if err != nil {
    return err
}
defer set.Close()

point, err := set.Lookup(metadata, []byte("account/7"), snapshot)
```

The directory is borrowed during `Open`. The set owns the opened table files.
Copies of a set share the same admission gate and close result. Concurrent
lookups are supported by the held readers. `Close` excludes new lookups, waits
for admitted lookups, then closes all owners in reverse order. A zero set is
closed, while an empty successfully opened set is valid and closes cleanly.

Run `sh BUILD` for native tests, coverage, race detection, and vet. Run
`sh BUILD_windows` for the Windows cross-compile.
