# DB21h — Encode the SST table index payload

Add a standalone Go package that packs a sequence of SST table index
entries into one bounded restart block. Each entry contains an opaque
separator key and one typed block handle. Encode the handle as the
entry's value using the checked block-handle codec.

Use the restart-block builder with restart interval one, as used for
table index blocks in LevelDB release 1.23. Preserve caller order and
key bytes. Separator choice, comparator order, extent validation and
file publication belong to the table layer. An empty input produces
the canonical empty restart block. Successful encoding returns an
owned payload. Any invalid handle or block-capacity refusal returns
no payload and preserves the appropriate typed lower error.

Verify independent byte-level decoding of every handle and separator.
Cover an empty input, binary and repeated opaque keys, exact restart
positions, the full admitted numeric handle width, unset fields,
entry-count and payload-capacity refusals, and detached input/output.
Qualify portable golden vectors, guided fuzz, race, negative controls,
both recipes, Linux/386 execution, Windows compilation and the exact
local dependency graph.

References:
- https://github.com/google/leveldb/blob/1.23/table/table_builder.cc
- https://github.com/google/leveldb/blob/1.23/table/format.cc#L15-L30

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
