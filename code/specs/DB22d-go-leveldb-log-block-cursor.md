# DB22d — Traverse one observed LevelDB physical log block

Add Go `storage-leveldb-log-block-cursor` above the checked
LevelDB 1.23 physical fragment codec. Its constructor takes the signed
absolute start of a 32,768-byte block and the bytes actually observed,
which may be short at the final block. Require a nonnegative aligned
start, no more than one block of bytes, and an observed exclusive end
within signed int64. Reject invalid start, size, and end in that order.
Own a detached copy of the observed bytes. Zero and refused cursors
are exhausted at offset zero.

Expose `New(blockStart int64, observed []byte) (Cursor, error)`,
`(*Cursor).Offset() int64`, and `(*Cursor).Next() (Item, bool, error)`.
An item has its absolute starting `Offset` and the lower codec's
`Fragment`. Decode and detach one fragment per successful step. Advance
the cursor by the exact frame extent, including the header. Multiple
value copies of the cursor can advance independently while sharing
the immutable observed bytes. Malformed input returns the zero item
and a sticky error, with the offending offset preserved.

A completely consumed observation ends normally. A full physical
block can leave one to six final bytes after the last frame. Consume
an all-zero trailer and end normally at the block boundary. Report
`ErrNonzeroTrailer` if that trailer contains another value. A short
observation with one to six remaining bytes reports
`ErrTruncatedHeader`. A type-zero, zero-length slot with a complete
header reports `ErrZeroTypeSlot` at its start before the ordinary codec.
This includes preallocated space acknowledged as a special case by the
upstream reader. Preserve the existing codec errors for an incomplete
payload, invalid block length, unknown type, or CRC failure. An
exactly seven-byte valid FULL or FIRST frame still passes through the
codec. Exhaustion returns the zero item, false and nil on every call.

This cursor reports physical evidence. Its caller supplies only one
block and is responsible for choosing the strict, preallocated or
crash-tail policy. Keep initial-offset seeks, file reads, reassembly,
corruption recovery and dropping incomplete logical records in later
separate slices.

Check independent wire cases for all four kinds, consecutive frames,
all trailer widths, each header and payload truncation, zero-type
slots, nonzero padding and corrupted bytes, including adjacent valid
frames behind an error. Cross the signed ceiling with a short aligned
block, verify detached output, forked cursors and sticky terminal
behavior. Use standard build recipes, race, vet, guided fuzz, named
controls, emulated i386, Windows compilation and exact build plans.

[LevelDB 1.23 log format](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/doc/log_format.md)
[LevelDB 1.23 reader](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/log_reader.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
