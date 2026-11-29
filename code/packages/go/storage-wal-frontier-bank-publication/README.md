# WAL frontier bank publication

This package publishes a new committed WAL frontier by writing four copies in physical order. It first captures and validates the selected prior bank at the caller's expected epoch, requires that the old copies be reconciled, and checks generation and commit-rank bounds before effects. Each page write is followed by one flush barrier; the report exposes the exact last slot, written block prefix and acknowledged-copy count on refusal.

The caller owns serialization across checkpoint admission, durable WAL commit, frontier publication and later data work. After any write or barrier error, the caller must restart, recapture and reconcile the durable frontier before retrying. `Published` is set only after all four barriers acknowledge.

```go
report, err := storagewalfrontierbankpublication.Publish(
    device, log, data, checkpoint, frontier, expected, committedLSN,
)
```
