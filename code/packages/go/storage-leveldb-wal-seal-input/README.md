# storage-leveldb-wal-seal-input

This package composes the immutable memtable inputs for one later LevelDB WAL
flush. It performs no filesystem, SST, manifest, writer, or deletion effects.

`Compose` consumes the old writer's stable `FreezeRuns` result and the full
older WAL recovery result captured under the same database owner. The caller
must serialize database lifecycle while composing and must use those producer
results without editing their exported sequence summaries. The function
validates WAL basename identity and order, sequence ceilings and the reported
older high-water against the pending writer cutoff. It relies on the producer
results to bind summaries to their immutable run contents; it does not walk
every entry to reconstruct that provenance.

The returned `Runs` order is pending `Active`, pending `Recovered`, then older
WALs from newest to oldest. This preserves existing point-read precedence for
identical internal keys. Empty runs count toward the standalone merge cursor's
64-run cap. `RetirementLogs` separately records every physical older and
pending WAL identity, including empty WAL files, because content merging alone
cannot identify every file that must later be retired. The live successor WAL
is not an input to `Compose` and must remain outside the retirement list.

An over-cap input is refused before any result escapes. A future owner must
also defer every filesystem effect until its admission succeeds and must keep
the complete retirement list until the table and manifest are durably
published.
