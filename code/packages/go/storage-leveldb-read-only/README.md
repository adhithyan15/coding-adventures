# storage-leveldb-read-only

This package opens one stable caller-held LevelDB directory, recovers its
manifest and selected WAL files, then holds verified readers for the recovered
live table set. The returned owner exposes snapshot point reads and the stable
last recovered sequence. It has no write API.

```go
db, err := storageleveldbreadonly.Open(directory, limits)
if err != nil {
    return err
}
defer db.Close()

result, err := db.Get([]byte("account/7"), db.LastSequence())
```

The directory is borrowed during recovery and table admission. The DB owns
the retained table files, and copies share one close state. Concurrent `Get`
calls are supported while the underlying readers allow concurrent `ReaderAt`.
`Close` waits for complete admitted lookups, then closes the held table set.
Values in returned hits are detached. `Get` after closing returns
`fs.ErrClosed` before inspecting the query.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the same commands on Windows.
