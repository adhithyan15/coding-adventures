# Storage LevelDB Table Catalog

This package binds a checked immutable LevelDB file version to exact `.ldb` or
`.sst` basenames supplied by the caller. It returns one observed name for every
live table, ordered by numeric file number, and refuses missing or ambiguous
evidence before a table is opened. The package performs no filesystem access.

```go
tables, err := storageleveldbtablecatalog.Bind(version, names)
```

The returned `Name` preserves the listing's exact spelling, and
`DeclaredSize` comes from the immutable manifest file version. A matching
`.dbtmp` does not count as evidence for a live table.

Run the maintained checks with `sh BUILD` and `sh BUILD_windows`. The guided
fuzz and mutation controls are:

```sh
go test -run=^$ -fuzz=FuzzBind -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
