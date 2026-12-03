# DB22m — Replay a LevelDB 1.23 log file through checked reads

Add Go `storage-leveldb-log-replay-stream` above the replay block
opener, physical fault classifier and bounded logical recovery state.
Use `New(reader io.ReaderAt, fileSize int64, maxRecordBytes int,
report func(Report)) (Reader, error)`, `(*Reader).Next() (Record,
bool, error)` and `(*Reader).Offset() int64`. Each detached Record
contains `Offset int64` and `Bytes []byte`. A nullable reporter
receives typed corruption evidence during Next. Its `Report`
contains `Kind`, `Offset int64`, `Bytes uint64`, and a logical
`Reason`. The kinds PhysicalBadLength, PhysicalChecksum and
LogicalDrop distinguish the three report sources. The caller
serializes use, retains a stable file view, keeps the Reader in
place after first use, and keeps the reporter from reentering it.

Validate nil reader, negative file size, and configured record cap
before any read. Start at physical offset zero. Open each actual
block exactly once when needed. Accept a checked fragment with its
raw type. Emit its logical drop report before returning a completed
record when both occur in one Feed. An unknown CRC-qualified type
can be followed by a good frame within the same block. Each report
offset is the physical fragment or fault position that triggered it.

Classify replay cursor faults using the exact observed block extent.
For a bad-length or checksum action, report the physical bytes
first and any pending logical drop second, then discard the rest of
that block and continue with the next observation. For preallocated
zero slots, discard the block without a physical report, while
retaining any pending logical drop report. A torn final header or
payload ends the file quietly, dropping any incomplete logical
chain. Normal file exhaustion has the same silent logical-tail
behavior. A short exact read or other source refusal, failed
classification or configured size refusal surfaces as a sticky
exact error and leaves Offset at the attempted block or offending
item. Do not read another block to return an already complete record.

At normal exhaustion Offset is the declared file end. The zero
Reader is exhausted. This profile starts at zero and exposes
trigger positions and typed device errors for the local storage
interface. Initial-offset resynchronization and manifest decoding
follow separately.

Check independently constructed wire histories and compare record
bytes, logical offsets, report ordering and byte counts with pinned
LevelDB 1.23. Verify torn final input, zero preallocation, unknown
valid types, CRC errors with plausible following bytes in the same
block, bad lengths, orphan fragments, empty-FIRST compatibility,
source failures, record limits and no speculative reads. Use both
recipes, race, vet, guided cases, named controls, real i386,
Windows compilation and exact adaptive plans.

[LevelDB 1.23 reader](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/log_reader.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
