# Storage LevelDB WAL Catalog Recovery

This package opens and replays an already-selected ordered WAL catalog through
a borrowed `fs.FS`. Each exact file is opened, replayed, and closed before the
next is opened. It returns all per-file frozen runs only after the complete
catalog succeeds, so an error never publishes a recovered prefix.

```go
recovered, err := storageleveldbwalcatalogrecovery.Recover(directory, logs, limits)
```

`Recovered.HasSequence` distinguishes an actual sequence zero from files that
contain no write operations. The returned `LastSequence` is the maximum present
sequence across the files. A `FileError` identifies the exact log and stage and
unwraps the original error.

Run `sh BUILD` and `sh BUILD_windows` for package checks. The guided fuzz and
named mutation controls are:

```sh
go test -run=^$ -fuzz=FuzzCatalogLogOrder -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
