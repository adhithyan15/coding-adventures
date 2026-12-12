# storage-sst-table-assemble

This package assembles one bounded, uncompressed LevelDB 1.23 style SSTable in
memory from a pull source of internal-key/value entries. It performs no file
I/O. Success returns one complete detached byte slice; any source, format,
ordering, or bound refusal returns a nil byte slice and zero receipt.

`Assemble` requires explicit positive limits for total table bytes, source
entries, entries per data block, and restart interval. The total byte limit
includes all data blocks, trailers, the empty metaindex, index, and footer; the
minimum canonical empty table is 74 bytes. The output size is checked against
the platform's `int` and signed file offset bounds before any source read.

Entries must be strictly increasing under LevelDB's internal-key comparator,
and each decoded sequence must be at or below the supplied cutoff. All
versions and tombstones are retained. Data blocks use the checked incremental
restart builder and are split at the configured entry bound or its hard byte
limit. Index entries use each data block's exact final internal key as a valid
non-shortened separator. Handles store payload sizes without the five-byte
block trailer. The metaindex is the canonical empty restart block, so this
profile has no filter block.

The assembler keeps one mutable data builder, a bounded incremental index,
and completed framed chunks. On success it allocates the final contiguous file
and copies those chunks, so peak transient memory is bounded by the output cap
plus the final copy and one block's builder state. It never snapshots a block
per entry. Source bytes are borrowed only until the next `Next` call.

The existing merge cursor has a no-error `Next`; adapt it with a tiny wrapper
that returns `(entry, ok, nil)`. Keeping the error in the source interface lets
fallible peers terminate assembly without exposing partial table bytes.
