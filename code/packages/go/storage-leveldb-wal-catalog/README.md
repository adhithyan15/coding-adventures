# Storage LevelDB WAL Catalog

This package selects the exact WAL basenames needed for one LevelDB 1.23
recovery attempt. It uses the checked LevelDB filename parser, filters by the
manifest log counters, rejects ambiguous selected aliases, and returns selected
files in numeric order. It never reads a directory or opens a file.

```go
logs, err := storageleveldbwalcatalog.Select(names, minimumLog, previousLog)
```

The `Name` field retains the spelling seen in the supplied listing. This matters
for legacy noncanonical names: two different spellings of a selected number
are refused rather than silently canonicalized.

Run the package checks with `sh BUILD` and `sh BUILD_windows`. The focused
guided fuzz and mutation controls are:

```sh
go test -run=^$ -fuzz=FuzzSelect -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
