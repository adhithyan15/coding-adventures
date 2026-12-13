# DB22zr Recover one physical LevelDB WAL file into a frozen run

Add Go `storage-leveldb-wal-file-recovery`. Replay a stable logical
file view into a private memtable, then return a detached frozen run
and recovered sequence high-water mark.

```go
type Limits struct {
    MaxRecordBytes int
    MaxOperations  int
    MaxFieldBytes  uint32
}
type Recovered struct {
    Run          storagelsmversionedmemtable.FrozenRun
    LastSequence uint64
    HasSequence  bool
}
type CorruptionError struct {
    Report storageleveldblogreplaystream.Report
}
func Recover(source io.ReaderAt, fileSize int64, limits Limits) (Recovered, error)
func RecoverWithEntryLimit(source io.ReaderAt, fileSize int64, limits Limits, maxEntries uint64) (Recovered, error)
func RecoverForAppend(source io.ReaderAt, fileSize int64, limits Limits) (Recovered, int64, error)
func RecoverForAppendWithEntryLimit(source io.ReaderAt, fileSize int64, limits Limits, maxEntries uint64) (Recovered, int64, error)
```

`Recover` and `RecoverForAppend` preserve their existing unbounded-by-entry
budget behavior. Their `Limits` still bound physical records, operations per
WriteBatch, and each key or value field. The two `WithEntryLimit` variants add
a caller-supplied per-file budget and return `ErrEntryLimit` when it is
exceeded. This budget is charged by the number of operations in each decoded
nonempty WriteBatch. Repeated operations that produce an identical internal
key are charged separately, even when the memtable resolves them to one stored
entry. This makes the budget a conservative upper bound on per-file retained
entries, not a count of distinct keys.

A zero entry budget admits an empty file and valid empty batches. It rejects
the first nonempty batch. Existing functions do not inherit this limit.

The caller owns the ReaderAt and its lifetime. Open the qualified
zero-offset log replay with its rejecting report policy. Return
errors from that no-read constructor before checking the operation
limit. A negative operation limit returns the WriteBatch
ErrInvalidOperationLimit before reading the first block, even for an
empty file. The callback turns the first upstream report into an
identifiable CorruptionError containing its exact Report. This error
matches this package's ErrLogCorruption.

For each complete logical record, first prepare the checked WriteBatch and
admit its sequence span using the caller's per-batch limits. These physical,
record, and WriteBatch validation errors take precedence over the entry-budget
check. Then compare its operation count to the remaining entry budget without
overflow. Only an admitted batch is installed into the private memtable, and
the budget is reduced after successful installation. The recovered sequence
is the highest Last in any nonempty admitted batch. A batch with no operations
has no effect on sequence state or the budget. Sequence zero can be present.
At qualified EOF freeze the private memtable and return the complete value.
The zero file may return an empty frozen run and absent sequence. No failure,
including an entry-budget refusal after earlier valid batches, publishes a
prefix; append recovery also returns a zero physical end on failure. No source
is closed or reopened. Retain the qualified lower reader's exact physical EOF
and fragment policies.

The result does not expose a charged-operation total. A later aggregate
catalog can count actual retained entries across admitted files, or expose
and propagate charged-operation totals when enforcing a cross-file operation
budget.

Compare original physical LevelDB WAL files and resulting frozen
byte order, visible values and sequence high-water mark. Verify
fragmented records, empty batches, multi-block reads, short IO,
checksum and semantic refusals after an earlier valid batch, and
zero result on refusal. Demonstrate no later block access after a
rejecting report or record. Include property tests, guided fuzz,
named controls, race, actual i386, Windows compile and exact build
plans.

[Batch application](DB22zq-go-leveldb-wal-batch-apply.md)
[Report policy](DB22zk-go-leveldb-log-replay-report-policy.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
