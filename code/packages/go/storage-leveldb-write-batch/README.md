# storage-leveldb-write-batch

This package decodes one complete LevelDB 1.23 WriteBatch payload from a WAL
logical record. It keeps the full unsigned 64-bit starting sequence and returns
ordered Delete and Put operations with detached key/value bytes. A later replay
layer is responsible for sequence-width and range checks before applying
operations.

The caller supplies a maximum operation count and per-field byte width. The
header count is checked before operation parsing, actual operations are bounded
as they are read, and malformed fields retain the lower length-prefixed codec's
exact errors. Every refusal returns an empty Batch.
