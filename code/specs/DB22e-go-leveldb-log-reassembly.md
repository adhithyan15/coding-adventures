# DB22e — Assemble checked LevelDB log fragments into a bounded record

Add Go `storage-leveldb-log-reassembly` above the checked physical
fragment type. Its caller supplies validated fragments in physical
sequence. Use `New(maxRecordBytes int) (Assembler, error)`,
`(*Assembler).Accept(fragment Fragment) ([]byte, bool, error)`,
`(*Assembler).Pending() (byteCount int, pending bool)`, and
`(*Assembler).Reset()`. The zero assembler has a zero-byte limit and
can represent an empty record. Return `ErrNegativeLimit` for a negative limit without
allocating. The caller owns one assembler and serializes its use.

With no pending record, FULL publishes a complete detached record
and FIRST starts an incomplete one. While pending, MIDDLE adds bytes
and LAST adds bytes and publishes the completed record. Report
`ErrSequence` on an orphan MIDDLE/LAST or a new FULL/FIRST while
pending. Report `ErrInvalidType` first for an unknown fragment type.
Apply the byte limit after type and sequence admission. Return
`ErrRecordTooLarge` if an addition exceeds the remaining configured
capacity, using subtraction before addition to avoid native int
overflow. Refusals return no record and preserve the pending state.

A zero-byte FIRST starts a real pending record. An empty FULL, or
an empty valid chain through LAST, returns complete true with a
zero-length record. Empty MIDDLE and LAST remain meaningful in a
pending chain. An incomplete step returns nil, false, nil.
Copy borrowed bytes before returning. The completed byte slice
can be mutated by the receiver and remains detached from any later
record. Reset discards a pending chain and preserves the configured
limit. Allocate only for observed bytes and keep the total logical
pending bytes within the limit.

Keep physical continuity, stream offsets, corruption resync,
compatibility with preallocated slots and older writers, and
dropping an incomplete file tail in a separate stream policy.
Check an independent trace model against all short operation
sequences, including reset, validation precedence, accumulation
limits, repeated refusal and detached inputs and outputs. Exercise
long chains and large configured limits without preallocating. Replay
records emitted by the independently checked writer through the
block cursor as integration evidence. Use both recipes, race, vet,
guided checks, named controls, i386, Windows compilation and the
exact build plans.

[LevelDB 1.23 reader](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/log_reader.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
