# DB22k — Model LevelDB 1.23 logical record recovery

Add Go `storage-leveldb-log-replay-records` above the raw physical
fragment type and the bounded logical reassembler. Give it a caller
configured record byte limit through `New(maxRecordBytes int)
(Replayer, error)`. Expose `Feed(offset int64, fragment Fragment)
(Outcome, error)`, `BadPhysical() Drop`, and `End()` on `*Replayer`.
One owner serializes calls and keeps a replayer in place after use.
Outcome contains `Bytes []byte`, `Offset int64`, `Complete bool`,
and `Drop Drop`. Drop has `Reason` and `Bytes uint64`.
The reasons distinguish no report, partial before FULL, partial
before FIRST, orphan MIDDLE, orphan LAST, unknown type, and bad
physical record. Keep file reads,
physical corruption reporting and block resynchronization outside
this package.

FULL and FIRST start from the current physical item. When an older
logical record is pending, a new FULL or FIRST discards it. Report
the discarded byte count if it was nonempty. An empty FIRST can be
followed by FULL or FIRST with no report, matching the pinned
reader's accommodation for older writers. FULL can return its
record together with the preceding partial-record report. FIRST
starts a fresh pending record. MIDDLE and LAST extend a pending
record and LAST publishes its original starting offset. Without a
pending record, they report their own payload length and emit no
record.

An unknown raw type reports its payload bytes together with any
pending bytes, then discards the pending chain. A separately
supplied bad-physical-record event discards any pending chain and
reports its byte count even if the chain was empty. The outer reader
owns the primary physical error and its dropped extent. File EOF
discards a pending chain silently. Return the lower configured
record-size error without exposing incomplete bytes when a known
fragment exceeds the cap. Clear any pending chain on that refusal
and return a zero outcome. Refuse a negative supplied offset with
`ErrNegativeOffset` before changing state. Use checked counts and owned
output data.

Verify the sequence against the pinned LevelDB 1.23 reader. Cover
all item types and event paths, empty FIRST compatibility,
orphan continuations, simultaneous full record and partial-drop
report, unknown type and bad-physical resets, torn EOF and hard
limits. Check absolute start offsets, repeated calls after discard,
exact report lengths and detached earlier records against an
independent model. Use both build recipes, race, vet, guided tests,
named controls, i386 execution, Windows compilation and exact plans.

[LevelDB 1.23 reader](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/log_reader.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
