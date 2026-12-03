# DB22n — Replay LevelDB logs from a requested byte offset

Extend Go `storage-leveldb-log-replay-stream` with
`NewAt(reader io.ReaderAt, fileSize, initialOffset int64,
maxRecordBytes int, report func(Report)) (Reader, error)`. Preserve
the existing constructor as the zero-offset entry point. Reject a
negative initial offset with a stable typed error and validate all
arguments before any source call. The first possible block starts
at the initial offset rounded down to 32 KiB. When the requested
offset is in the last five bytes of a block, start at the next
block. Handle offsets at or beyond the file end without a read,
including a rounded block start at or beyond the file end. Avoid
overflow near the highest signed offset and preserve the existing
safe behavior on 32-bit builds. Before first use, Offset is the
first attempted block start or the declared file end.

Decode physical frames from the selected block boundary to keep
physical faults and skipped regions observable. A checked frame
whose header starts below the requested offset is skipped and
ends resynchronization, matching the LevelDB 1.23 bad-record
marker at that boundary. Resynchronization initially applies to
a positive offset. Suppress eligible MIDDLE frames until a LAST,
which is also suppressed and ends resynchronization. An eligible
FULL, FIRST, unknown frame, or classified block fault ends
resynchronization. A normal trailer or exhausted full block retains
it into the next block. Accept an eligible record starting exactly
at the requested offset and keep detached output with the true
original header offset.

Preserve report order, kinds and trigger offsets. For a checked
frame, the report filter's consumed position is immediately after
the payload. For a block fault that discards the remainder, it is
the end of the observed block. Emit a report only when its byte
count fits in the interval from the requested offset to that
consumed position, including equality. Preserve sticky source and
record limit errors, exact read sizing, no eager reads, and
silent incomplete tails. Leave the existing raw-type vocabulary
and unknown-type policy in place for both entry points.

Check the original LevelDB initial-offset examples, exact record
boundaries, entire and partial blocks, pre-floor frames and
corruption, MIDDLE/LAST resynchronization events, exact report
filter seams, no reads in skipped blocks, and signed-width
limits. Compare independent wire histories against pinned LevelDB
1.23. Run both recipes, race, vet, guided cases, named controls,
actual i386, Windows compilation and the exact dependency plan.

[LevelDB 1.23 reader](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/log_reader.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
