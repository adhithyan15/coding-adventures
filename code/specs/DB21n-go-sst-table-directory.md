# DB21n — Check the SST footer directory against the table size

Add a standalone Go package that takes a decoded table footer and a signed
whole-file byte size. Compute the footer's starting byte only after checking
that the fixed footer fits. Use that offset as the exclusive upper bound
when resolving both metaindex and index handles through the checked physical
extent package.

Require the metaindex's complete extent to end at or before the index's
starting byte. This permits ordered gaps and prevents overlap or reversed
extents. The reader profile accepts the established uncompressed block
size limits and checked signed file offsets. Preserve typed lower extent
failures. Return a typed error for an undersized table and for unordered or
overlapping directory extents. Failure returns a zero directory.

Return the footer offset and both checked scalar extents. This layer reads
no bytes and performs no I/O. Data-block handles referenced within an index,
filter contents, comparison order and file opening belong to later layers.

Check fully adjacent and intentionally gapped valid layouts, footer-only
and negative lengths, truncation into each block's trailer, reversed and
overlapping metadata, unrepresentable numerical handles and MaxInt64
file-size arithmetic. Qualify an independent interval oracle, portable
fixtures, guided fuzz, race, mutation controls, both recipes, Linux/386
execution, Windows compilation and the exact admitted dependency graph.

References:
- https://github.com/google/leveldb/blob/1.23/table/table_builder.cc#L212-L248
- https://github.com/google/leveldb/blob/1.23/table/format.h#L43-L78

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
