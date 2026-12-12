# DB22c — Append one LevelDB logical log record through exact WriterAt

Add Go `storage-leveldb-log-record-write` above the checked
LevelDB 1.23 record planner, physical fragment codec and exact
WriterAt primitive. Use `Append(writer io.WriterAt, offset int64,
payload []byte) (end int64, err error)`. The caller supplies an
exclusive append position and keeps the payload stable during the
call. Borrow it for that duration and retain no data after return.

Refuse a nil interface using the existing exact writer error.
As with the exact writer, a typed nil is governed by its method.
Then check the full signed append extent with the logical planner
before issuing any write. Return zero and the exact validation error
on refusal. A nil payload and an empty nonnil payload both append an
empty logical record. Empty logical records still consume one header.

Walk the checked plan once. At each step, issue an exact call for any
nonempty zero trailer, followed by an exact call for the encoded
physical frame. Each fragment write includes its header and payload
together. Write nothing before the requested start or past the
checked end. Later frames are encoded as needed, with live scratch
bounded by one block and constant-size planner state. On success,
return the planner's exclusive end after every exact call succeeds.

At the first write refusal, return zero and the original error.
The device may already have retained earlier bytes or part of the
failed call. Stop immediately, including on a full count accompanied
by an error or a short count with no error. The caller owns recovery
of the affected extent. This package issues no reads, retry, rollback,
truncate, sync, or publication and claims no durable acknowledgement.

Check exact bytes against an independent wire writer using standard
Castagnoli checksum arithmetic. Cover all start remainders, empty and
split records, the zero-length FIRST case, all short trailers, exact
and overflowing signed ends, and byte ownership. Inject partial and
contract-violating counts and errors at each planned call. Compare
prefix effects, check that no later call was issued, and verify
reopening a real file. Run both recipes, race, vet, guided cases,
named mutation controls, emulated i386, Windows compilation, and the
exact adaptive graph. Reader traversal and replay follow separately.

[LevelDB 1.23 log format](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/doc/log_format.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
