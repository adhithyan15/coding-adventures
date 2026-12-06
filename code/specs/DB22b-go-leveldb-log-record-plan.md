# DB22b — Plan fragments and trailer padding for one logical log record

Add Go `storage-leveldb-log-record-plan` above the checked
LevelDB 1.23 physical fragment codec. Given a signed absolute append
offset and a signed logical payload length, produce an immutable
plan with the exclusive output end and an independent cursor. The
cursor yields a bounded-size instruction for each fragment, with
any zero trailer padding before it, its absolute offset, its
physical fragment type, and its payload offset and length.

Skip the last one to six unused bytes of a block as zero padding
before a new fragment. With exactly seven bytes remaining and
nonempty payload, the first fragment has zero payload and type
FIRST. Continue at the next block. An empty logical record emits
one FULL frame with zero payload. A record fitting in one fragment
uses FULL. Split records use FIRST, any MIDDLE fragments, and LAST.
Nonterminal fragments fill the rest of their blocks.

Refuse negative offset and length. Check the complete extent
before returning a cursor, including padding, payload bytes and
every seven-byte header. Reject an end outside signed int64.
Compute the allocation-free plan and end without walking across a
number of blocks proportional to length. Avoid overflow in
ceil-division or multiplication. Keep cursor state constant size,
including for very large admitted lengths. Cursor exhaustion is
stable. A refused or zero plan yields no fragments.

Check independent layouts at every starting remainder around the
header boundary, full and almost full blocks, zero-length and
multiple fragments, the exactly-seven-byte case, and both exact
and overflowing signed ends. A separate model with wider arithmetic
checks whole plans whose lengths would be impractical to enumerate.
Replay bounded plans through the admitted physical codec to check
their padding, types, offsets and bytes. Use both recipes, race,
vet, guided checks, mutation controls, i386 execution, Windows
compilation and the exact build graph.

[LevelDB 1.23 log format](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/doc/log_format.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
