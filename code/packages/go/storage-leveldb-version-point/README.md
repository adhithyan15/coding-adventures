# storage-leveldb-version-point

This package applies an immutable manifest version's LevelDB point-read file
order to a table callback. It checks overlapping level-zero files newest first,
then the one lower-bound candidate from each higher level. A missing result
falls through; the first value or deletion stops the search.

```go
result, err := storageleveldbversionpoint.Lookup(version, readTable, userKey, snapshot)
```

The callback is borrowed for one call and is not retained. Returned value bytes
must already be detached by the callback. The result includes the winning file
number; use `Point.Kind` to distinguish a hit whose file number is zero from a
complete miss. The package performs no filesystem access.

Run `sh BUILD` for native tests, race detection, coverage, and vet. Run
`sh BUILD_windows` for the Windows command list.
