# storage-leveldb-live-table-point

This package opens one exact live table identity from a recovered manifest
catalog, verifies index separators against all referenced data blocks, and
provides snapshot-aware LevelDB point lookups while holding that file. Coverage
admission reads each data block once. The reusable table reader then reads the
footer and index again before point queries begin.

```go
table, err := storageleveldblivetablepoint.Open(directory, binding)
if err != nil {
    return err
}
defer table.Close()
result, err := table.Lookup([]byte("account/7"), snapshot)
```

The directory is borrowed. The table owns the exact opened regular file until
`Close`. Copies share the same read gate and close result. Concurrent lookups
are supported when the held file provides a concurrent `ReaderAt`. Close
prevents new lookups, waits for active lookups, and then closes the held file
once. Lookups after Close return `fs.ErrClosed` before query validation.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
