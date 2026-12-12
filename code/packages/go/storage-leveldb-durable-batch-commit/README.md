# storage-leveldb-durable-batch-commit

This package binds one canonical bounded WriteBatch to the exact immutable
memtable plan decoded from those bytes. `Prepare` accepts an explicit first
sequence and the same `Limits` used for recovery. It performs bounded wire
encoding, then sequence-span and internal-key admission, without receiving a
memtable or writer. The returned `PreparedBatch` is opaque and copyable; its
`Span` is immutable. Caller keys and values need only remain stable through
the synchronous preparation call.

`Append` checks the prepared value and appends at the caller's exclusive offset
through the qualified durable append primitive. Only acknowledged Sync success
returns an opaque `SyncedBatch` authorization. An error, including a lost Sync
acknowledgement after the device applied it, returns a zero authorization.
`Install` checks the table before the token, and publishes only an acknowledged
plan. Tokens are copyable and may be reused with independent owners.

`Publish` remains the synchronous convenience path. It checks the table before
physical effects, then composes `Append` and `Install`. Write or Sync failure
returns the exact lower receipt and error, leaving memory unchanged. A
successful return means the bytes are durable and the plan is installed.

The caller owns file identity, offset serialization, memtable read/write
serialization, and recovery after uncertain append errors. An uncertain end
must be repaired by checked reopen/tail restore before another append. The
package does not retain the writer, table, or caller buffers.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
