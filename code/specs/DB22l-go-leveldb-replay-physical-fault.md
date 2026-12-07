# DB22l — Classify an observed LevelDB replay block failure

Add a small Go classification package for LevelDB 1.23 physical
replay evidence. It accepts the absolute observed block start,
observed byte count, absolute failing position and exact replay
cursor error. Expose `Classify(blockStart int64, observedBytes int,
offset int64, fault error) (Decision, error)`. Decision contains
`Action` and `DropBytes int`. The actions are EndOfFile, SkipBlock,
ReportBadLength and ReportChecksum. Check nonnegative alignment,
capacity and signed end before validating the failing position.
The failing position must be within the observed bytes. Return
ErrInvalidObservation, ErrInvalidOffset or ErrUnexpectedFault for
refused evidence. Reject incompatible shapes such as a torn header
in a full observed block or a checksum failure with fewer than seven
remaining bytes.

A short observed final block ending in a torn header or incomplete
payload is file end under LevelDB recovery. A declared payload
extending past the short final observation is also file end, even
if its advertised size crosses the nominal block boundary. A
full observed block with a record extending past the physical
boundary produces a bad-length report for its remaining bytes.
A checksum failure produces a checksum report for the remaining
bytes in either observation shape. A type-zero, length-zero
preallocation slot drops the rest of the observed block without
an independent physical report.

The caller owns logical pending-record handling. A final torn
observation ends that logical replay quietly. A dropped block may
still cause a separate logical report for a discarded pending
record. Source read errors, initial-offset skips and corruption
callback filtering belong to the file replay layer. Never turn a
strict cursor's unknown-type or nonzero-trailer errors into replay
actions, since the replay cursor reports different observations
for those cases.

Check full and short observations, every actionable and unrelated
error, exact remaining counts, impossible offsets, signed-file
boundaries and poisoned observations. Verify classification
against the pinned upstream order and exact replay cursor outputs.
Use both recipes, race, vet, guided cases, named mutation controls,
actual i386, Windows compilation and exact plans.

[LevelDB 1.23 reader](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/log_reader.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
