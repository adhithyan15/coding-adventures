# storage-sst-block-lower-bound

This package scans an immutable checked restart block and returns the first
entry at or after a query under a caller-provided comparator. It validates key
reflexivity and strict order across the entire cursor before returning a
candidate, including entries after that candidate.

```go
entry, found, err := storagesstblocklowerbound.LowerBound(block, query, compare)
```

Comparator errors are preserved. Any refusal returns a zero entry and false.
The cursor supplies detached key and value bytes. This linear checked search
serves as a correctness reference for later restart-point seeking.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
