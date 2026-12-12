# storage-sst-index-search

This dependency-free package owns opaque SST separator keys under a caller's
strict ordering and provides binary lower-bound search. The comparator defines
the key domain and order, so the package does not interpret key bytes.

```go
index, err := storagesstindexsearch.New(separators, compare)
if err != nil {
    return err
}
position, found, err := index.LowerBound(query)
```

Construction enforces the 16,384-key and one-MiB profile, comparator
reflexivity, and strict adjacent order before copying the keys. Each query is
validated and comparator errors are preserved. The returned index is immutable
and may be shared by concurrent callers if its comparator is concurrency-safe.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
