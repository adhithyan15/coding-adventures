# storage-leveldb-wal-batch-apply

This package applies one decoded LevelDB WriteBatch to a versioned memtable.
It checks the raw WAL sequence span before mapping operations to individual
sequences, then calls the memtable's atomic batch API once. A late decoder,
sequence, key-width, or memtable refusal returns no span and publishes no
partial update.

An empty valid batch has no sequence span and does not touch the memtable. The
caller serializes reads and writes using the memtable's existing ownership
contract.

`Prepare` performs the same complete admission without receiving or touching a
memtable. It returns an opaque, copyable `PreparedApply`; `Span()` exposes the
admitted sequence range without exposing its owned mutations. After an
external durability step succeeds, `InstallPrepared` installs that plan into
the caller's serialized memtable owner without repeating wire or sequence
validation. The plan contains no table or file references and can be installed
into more than one independent table. `Apply` remains the convenience path
that checks a nil memtable first, then prepares and installs in one call.
