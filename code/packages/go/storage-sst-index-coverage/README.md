# Storage SST Index Coverage

This package checks the separator promises that make a whole-table miss safe.
It first reads and validates the table directory and complete ordered index,
then opens each referenced data block in physical order. Each block must be
nonempty, its separator must be at or after its final key, and the prior
separator must be strictly before the next block's first key.

```go
err := storagesstindexcoverage.Verify(reader, fileSize, comparator)
```

The comparator is checked for every index separator before data reads begin.
Comparator and reader errors are preserved. Verification stops at the first
refusal and reads each admitted data frame once. The reader is borrowed and
never closed. A successful result is a call-scoped fact; keep the backing view
and comparator stable when relying on it later.

Run `sh BUILD` and `sh BUILD_windows`. The guided fuzz and named mutation
controls are:

```sh
go test -run=^$ -fuzz=FuzzOwnSeparator -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
