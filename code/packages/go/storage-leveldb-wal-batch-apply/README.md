# storage-leveldb-wal-batch-apply

This package applies one decoded LevelDB WriteBatch to a versioned memtable.
It checks the raw WAL sequence span before mapping operations to individual
sequences, then calls the memtable's atomic batch API once. A late decoder,
sequence, key-width, or memtable refusal returns no span and publishes no
partial update.

An empty valid batch has no sequence span and does not touch the memtable. The
caller serializes reads and writes using the memtable's existing ownership
contract.
