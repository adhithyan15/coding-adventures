# storage-leveldb-flush-version-edit

This pure package composes one LevelDB VersionEdit for a sealed WAL flush. It
persists the active WAL number, clears the prior-log number after the owner has
proved full sealed coverage, advances the file-number scalar, records the live
active sequence, and optionally adds the completed level-zero table. It returns
the canonical raw VersionEdit record; log-fragment framing and durable manifest
append are separate operations.

The caller must provide prior counters and live/table summaries from one
serialized DB owner. Compose checks scalar ordering and table key bounds but
cannot authenticate caller-supplied histories or table contents. It performs
no filesystem or allocator effects.
