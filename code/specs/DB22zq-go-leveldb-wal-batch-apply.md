# DB22zq Apply a checked LevelDB WAL batch to the Go memtable

Add Go `storage-leveldb-wal-batch-apply`. Compose the qualified
WriteBatch decoder, sequence span and mutable memtable's atomic
batch method for one complete logical WAL record.

```go
func Apply(
    memtable *storagelsmversionedmemtable.Memtable,
    wire []byte, maxOperations int, maxFieldBytes uint32,
) (storageleveldbsequencespan.Span, error)
```

A nil owner refuses first with the memtable ErrNilMemtable.
Decode the complete record with the exact given bounds. On decoder
refusal return its exact error and zero Span. Qualify the decoded
first sequence and actual operation count. Return its exact error
and zero Span on refusal. A successfully decoded and qualified
empty record returns the absent Span without changing the owner.

Map each nonempty operation to one explicit memtable mutation in
the same order. The first record receives the span's First,
each subsequent record advances by one, and the last receives Last.
Use the qualified corresponding Put or Delete kind. Call the
memtable atomic batch operation once. Return its exact error and
zero Span if a valid WAL record contains a key beyond the memtable
profile limit or another memtable refusal. Subsequent operations
must not publish after any refusal. Success returns the admitted
sequence span. Reads and retained results follow the memtable's
ownership and external synchronization contract.

Check original LevelDB WAL batches and newest visible values and
tombstones at selected snapshots. Include exact order, duplicate
keys at different sequences, empty keys and values, sequence
boundaries and late oversize key rejection after an earlier
would-be replacement. Verify existing and zero-value owners,
detached wire, exact refusal precedence, frozen snapshots,
race, guided fuzz, negative controls, actual i386, Windows
compilation and exact dependency plans.

[WriteBatch decoder](DB22zn-go-leveldb-write-batch-decode.md)
[Sequence span](DB22zo-go-leveldb-sequence-span.md)
[Atomic memtable](DB22zp-go-atomic-memtable-batch.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
