# storage-leveldb-current-recovery

This package is the owning orchestration for one LevelDB recovery request. It
reads the caller-owned directory's CURRENT pointer, holds exactly the selected
manifest through checked version replay, then closes that manifest before
returning the detached version snapshot. It never closes or otherwise owns the
directory.

Recovery errors take precedence over close errors. If recovery succeeds but
closing the selected manifest fails, the close error is returned and no
snapshot is exposed. A successful call returns the exact admitted CURRENT
pointer together with its immutable version snapshot.

```go
recovered, err := storageleveldbcurrentrecovery.Recover(
    directory, comparatorName, storageleveldbheldversionrecovery.Limits{
        MaxRecordBytes: 1 << 20,
        MaxEntries:     1 << 16,
        MaxFieldBytes:  1 << 20,
    },
)
```

The supplied filesystem remains caller-owned and reusable. Any selected file
view must stay stable for the duration of replay.
