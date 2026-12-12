# storage-sst-block-lower-bound

This package validates every key in an immutable checked restart block under a
caller-provided comparator. It exposes detached first and last keys, or the
first entry at or after a query. The lower-bound scan checks strict order across
the entire cursor before returning a candidate, including entries after it.

```go
entry, found, err := storagesstblocklowerbound.LowerBound(block, query, compare)
bounds, found, err := storagesstblocklowerbound.KeyBounds(block, compare)
```

Comparator errors are preserved. Any refusal returns a zero entry and false.
An empty block returns zero Bounds and false. The two bound slices have
independent storage, including for a singleton. The cursor supplies detached
key and value bytes. This linear checked search serves as a correctness
reference for later restart-point seeking.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
