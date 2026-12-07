# Storage LevelDB Directory Recovery

This package composes a read-only recovery pass over one caller-held LevelDB
filesystem view. It first recovers `CURRENT` and the exact selected manifest,
then calls `ReadDir(".")` once, binds live table names, and selects WAL names
from the same directory. `Discover` returns this detached catalog without
opening WAL or table files; `Recover` then reuses it to replay WAL files.
Errors stop the pass at the first refusing stage, and no partial result escapes.

The directory remains owned by the caller. Keep its file views stable for the
whole call. Directory entry names are used as supplied; entry types are ignored
because the table and WAL openers validate the held file objects themselves.

```go
discovery, err := storageleveldbdirectoryrecovery.Discover(
    directory,
    "leveldb.BytewiseComparator",
    manifestLimits,
)
```

`Discover` performs no WAL or table data reads. To perform the complete pass:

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
