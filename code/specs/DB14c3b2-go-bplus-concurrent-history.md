# DB14c3b2 — Check concurrent B+ reads and writes through WAL

Run the real B+ catalog lookup and propagated upsert while
concurrent clients share one device gate. Start with one key and
one root leaf so the history checker isolates the effects of
concurrent storage operations.
[Ready WAL histories](DB14c3b1-go-ready-wal-concurrent-history.md) · [B+ transaction](DB13c7d-go-bplus-propagated-transaction.md)

Add the Go verification package `storage-bplus-concurrent-history`.
Use the admitted memory and sparse timed HDD devices. Initialize
the Ready checkpoint and seed the catalog and empty root leaf
through the existing WAL-backed root transaction.

Run bounded batches of Get and Put with the parallel worker
runner. Hold one complete device interval for each lookup or
transaction. Use unique transaction IDs and record real begin
and end events around the interval. Enforce overlap between
at least two calls with channels. Include both absent and
present empty values, distinct byte strings, and a lookup
that begins after a known successful upsert.

Use `storage-bplus-catalog-lookup.Lookup` for Get and the
propagated transaction entry point for Put. Check its Ready
checkpoint and real WAL and data replay receipts. Keep the
test data within one leaf and check that no root allocation
was needed.

After the workers join, restart from the durable device. Capture
the final lookup as the last observed event and check the whole
completed history with the register replay checker. Compare its
witness and the durable B+ value, catalog root, and log commit
sequence. Vary invocation ordering and physical placement.
Keep the decode, search and publication paths in the fixture.

Run race, vet, tidy, both lists, 386 and guided bounded
workloads. Named controls must reject stale successful reads
and replaying a witness without its real-time constraints.
