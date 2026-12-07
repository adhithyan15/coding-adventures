# Storage LevelDB Directory Recovery

This package composes a read-only recovery pass over one caller-held LevelDB
filesystem view. It first recovers `CURRENT` and the exact selected manifest,
then calls `ReadDir(".")` once, binds live table names, and selects and replays
WAL files from the same directory. Errors stop the pass at the first refusing
stage, and no partial `Recovered` value escapes.

The directory remains owned by the caller. Keep its file views stable for the
whole call. Directory entry names are used as supplied; entry types are ignored
because the table and WAL openers validate the held file objects themselves.

```go
recovered, err := storageleveldbdirectoryrecovery.Recover(
    directory,
    "leveldb.BytewiseComparator",
    storageleveldbdirectoryrecovery.Limits{Manifest: manifestLimits, WAL: walLimits},
)
```

`Recovered.LastSequence` is the maximum of the manifest counter and any
sequence present in a recovered WAL. `Recovered.Manifest` retains the exact
CURRENT pointer and immutable manifest snapshot. `Tables` and `WAL` contain the
fully admitted catalogs.

Run `sh BUILD` and `sh BUILD_windows` for package validation. The guided fuzz
and named mutation checks are available with:

```sh
go test -run=^$ -fuzz=FuzzDirectoryEntryBasename -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
