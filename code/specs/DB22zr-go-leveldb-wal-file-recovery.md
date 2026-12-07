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
```

The caller owns the ReaderAt and its lifetime. Open the qualified
zero-offset log replay with its rejecting report policy. Return
errors from that no-read constructor before checking the operation
limit. A negative operation limit returns the WriteBatch
ErrInvalidOperationLimit before reading the first block, even for an
empty file. The callback turns the first upstream report into an
identifiable CorruptionError containing its exact Report. This error
matches this package's ErrLogCorruption.

For each admitted logical record call the checked WAL batch adapter
with the caller's remaining limits. Return its exact error if a
record refuses. The recovered sequence is the highest Last in any
nonempty admitted batch. A batch with no operations has no effect
on sequence state. Sequence zero can be present. At qualified EOF
freeze the private memtable and return the complete value. The zero
file may return an empty frozen run and absent sequence. No failure
publishes a prefix, and no source is closed or reopened. Retain the
qualified lower reader's exact physical EOF and fragment policies.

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
