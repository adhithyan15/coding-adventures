# DB05e3b3h1 — Admit mapping and erase-intent records in sequence

Give committed publish, loss and erase-intent records one durable sequence.
Preserve the [mapping-only ordering rule](DB05e3a-ftl-replay-sequence.md)
when all records are mapping records. The caller takes the `Slot` value
from a [qualified protected read](DB05e3b3g3b-ftl-protected-mixed-record-reader.md).

In the pure Go package `ftl-metadata-replay-order`, use an immutable
`Cursor` holding the last nonzero sequence and its complete canonical
52-byte frame. The zero cursor represents an empty stream. Its
`LastSequence() (uint64, bool)` method reports the observed rank. Define
`Admit(cursor Cursor, record ftlmetadatarecordslot.Observation) (Cursor,
Outcome, error)` with `Accepted` and `Duplicate` outcomes and an unused
zero outcome.

Require a committed mapping or erase-intent observation with the inactive
record field at its zero value. A wrong state, unknown family or nonzero
inactive field returns a typed shape refusal. Pass the selected record
to its codec to build the canonical frame. Preserve the codec's exact
error identity on refusal. All refusals
return the original cursor and a zero outcome. Valid sequence one
starts the stream. The exact successor advances it. At the last
sequence, full frame equality admits a duplicate with the same cursor.
A different frame at that sequence returns a conflict, including equal
ranks from different families. Behind-cursor records and gaps have
distinct errors. Successor arithmetic covers the full `uint64` range.

The stored frame is a value and owns its bytes. Mutating a caller's
erase mask after admission cannot change the cursor or the duplicate
decision. Sequence admission uses record bytes as its identity. The
qualified reader retains physical coordinates and block generation for
subsequent media validation and recovery. Applying a publication, loss
or retained erase intent and advancing a recovery operation together
uses a separate transition.

Compare against an independent cursor model over short mixed histories.
Include invalid observations, codec-field precedence, erased and
spent slots, `MaxUint64` arithmetic, exact retries, same-rank mixed
families, differing masks and retained predecessor cursors. Compare the
mapping-only decisions to the admitted ordering package. Use the emitted
recipe, race, vet, bounded guided fuzz and named mutation controls for
gap acceptance and sequence-only duplicate checks.

## Local evidence

Commit `b4c2c57d810` matched 954,304 independent four-step decisions,
including 133,480 advances and 10,344 duplicates. The caller's mask
mutation and retained predecessor cursor checks passed. Native tests
also compared mapping-only behavior and seeded the portable maximum
rank internally.

The emitted recipe passed at 100% statement coverage with race and
vet in a fresh path with spaces. The 100,000-input guided campaign
and both named mutation controls passed. Linux/386 passed under QEMU
and a Windows/amd64 test binary compiled. Both recipe lists use the
same three package-relative Go commands. The graph gained one package
row and the recipe inventory gained one command list.
