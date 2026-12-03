# DB22i — Expose LevelDB 1.23 replay facts in the physical block cursor

Extend Go `storage-leveldb-log-block-cursor` with
`NewForReplay(blockStart int64, observed []byte) (Cursor, error)`.
Reuse the strict constructor's signed extent, alignment, capacity
and owned observation contract. The zero cursor and the existing
`New`, `Next` and `Offset` behavior retain the strict profile.

A replay cursor reads a checked physical frame with the raw type
decoder. Return any checksum-qualified type at its starting offset
and advance by its exact full extent. An unknown type is evidence
for the higher record replay policy. In particular, a valid unknown
frame followed by a known good frame can be traversed in the same
block. A checksum, extent or truncation error is sticky and preserves
the offending offset. An explicit type-zero, length-zero slot still
reports the distinct preallocation result before checksum work,
including if its header checksum bytes are nonzero.

At a complete observed block, consume a trailing one to six bytes
regardless of their contents as permitted by the pinned reader. A
short observation still reports a torn header when it has one to
six unconsumed bytes. Preserve the raw decoder's short-payload,
invalid-boundary and checksum errors and the strict cursor's
nonzero-trailer error. Keep file EOF, read error, reporting,
resynchronization and logical fragment policy in later packages.

Cross all 256 type bytes, exact checksum acceptance and refusal, all
short-trailer widths with zero and nonzero data, reserved slots and
truncated headers and payloads with independent byte fixtures. Check
the strict and replay views of identical data, continuing behind an
unknown valid frame, sticky errors and cursor forks. Run both recipes,
race, vet, guided checks, named controls, i386 execution, Windows
compilation and exact affected build plans.

[LevelDB 1.23 reader](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/log_reader.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
