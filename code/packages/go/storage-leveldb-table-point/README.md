# storage-leveldb-table-point

This package resolves one LevelDB 1.23 snapshot lookup from a checked source
that exposes the first internal key at or after a probe. The probe uses the
requested user key, snapshot sequence, and value kind. A same-sequence value
therefore wins over a same-sequence deletion, matching LevelDB's internal-key
order. A visible deletion is returned as `Deleted`; a value with an empty
payload remains distinguishable as `Value`.

```go
result, err := storageleveldbtablepoint.Lookup(table, []byte("account/7"), 42)
```

The source must remain stable for the call and implement the bytewise ordering
of `storage-leveldb-internal-key`. Successful values are detached. The package
does not own table lifetime or coordinate searches across multiple sources.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
