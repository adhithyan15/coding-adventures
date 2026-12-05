# storage-leveldb-bootstrap-linux-retry

This package composes the held namespace assessor, Linux directory adapter,
and pure retry executor into one one-shot operation:

```go
receipt, err := storageleveldbbootstraplinuxretry.ApplyRoot(root, 64, 1024)
```

`ApplyRoot` clones the caller's directory identity, acquires one conventional
LevelDB `LOCK` lease, captures a bounded recognized snapshot, and applies only
the pure planner's canonical actions through the held Linux adapter. The
adapter and cloned root close before the assessment session releases the
lease. The returned receipt reports file effects and readiness for a later
normal database open; this package does not open the database or transfer the
lease.

The caller must keep exclusive namespace ownership against noncooperating
writers during the call. The kernel lease excludes cooperating LevelDB
owners. Unsupported platforms fail closed before namespace inspection or
bootstrap writes.
