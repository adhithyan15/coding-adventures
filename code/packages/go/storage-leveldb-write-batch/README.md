# storage-leveldb-write-batch

This package encodes and decodes one complete LevelDB 1.23 WriteBatch payload
from a WAL logical record. It keeps the full unsigned 64-bit starting sequence
and returns ordered Delete and Put operations with detached key/value bytes. A
later replay layer is responsible for sequence-width and range checks before
applying operations.

The caller supplies a maximum operation count and per-field byte width. The
header count is checked before operation parsing, actual operations are bounded
as they are read, and malformed fields retain the lower length-prefixed codec's
exact errors. Every refusal returns an empty Batch.

`Encode` checks the operation count, kind, Delete value shape, field widths,
and complete integer-sized wire extent before allocating. On success it returns
one detached batch with a little-endian header and canonical uint32-varint
fields in the original operation order. Deletes accept nil or empty values; a
nonempty Delete value is rejected rather than silently discarded. The batch's
sequence is written as the raw uint64 carried in its header.
