# storage-lsm-run-intent-journal

This package stores bounded run-operation evidence as one typed DBRI frame
per LevelDB logical log record. Its run IDs are journal-evidence IDs local to
the transcript. The package has no Store binding and proves no mapping to a
future Store ID; a later adapter must qualify identity, refusal, and recovery
alignment.

The journal performs a strict cold scan and a serialized append session. The
caller must keep one live Session owner for an intended log lifetime and retire
all aliases before reopening; the package does not detect independently opened
cursors. It
does not acquire locks, discover or repair files, remove runs, prove physical
file identity, or establish Store cleanup authority. Complete readable bytes
are evidence, not proof that a historical Sync returned success.

For canonical 64-byte event payloads beginning at offset zero, the record-plan
cursor has an initial transient followed by a 3,230-record period. Only zero
and four bytes of padding are reachable; the first four-byte gap precedes
record index 3,230. Planner tests for other gap widths and exactly seven bytes
remaining exercise the lower planner contract, not journal histories.

The empty capability declaration means this package directly calls no ambient
host service. `io.ReaderAt` and `SyncWriter` are ordinary caller-supplied Go
interfaces, not generated or sandbox-sealed capability types; a future host
adapter must declare and enforce its own grants.

See [DB22zzg9](../../../specs/DB22zzg9-go-lsm-run-intent-durable-journal.md)
for the bounded format, state transitions, exact read/write work accounting,
and refusal contract.
