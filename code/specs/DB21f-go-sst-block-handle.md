# DB21f — Encode and decode canonical SST block handles

Add a standalone Go codec for two consecutive unsigned 64-bit varints, the
file offset and stored payload length of an SST block. The payload length
excludes the block trailer. Encode using the shortest wire representation
for each field. Decode from the beginning of a byte slice and return the
exact encoded length, leaving any trailing bytes for the caller. Use at
most ten bytes per field. No file or block contents are accessed.

Match the canonical BlockHandle representation in LevelDB release 1.23.
Treat the all-ones uint64 sentinel as an unset field and refuse it on both
encode and decode. Both zero and the largest admitted value, 2^64-2, are
representable. Refuse truncated, overflowing and nonminimal encodings.
A failed decode returns a zero handle and zero bytes consumed. Encoding
returns detached bytes and decoding only returns scalar values. File extent
checks, payload size profiles and fixed table footers are separate contracts.

Use portable goldens with decimal strings for exact 64-bit numbers. Validate
against independent base-128 arithmetic and a concatenated stream, including
all widths, every truncation point, overlong/overflowed representations,
the unset sentinel and trailing data. Qualify bounded fuzz, race, negative
controls, both build recipes, Linux/386 execution, Windows compilation and
the standalone build graph.

References:
- https://github.com/google/leveldb/blob/1.23/table/format.cc#L15-L30
- https://github.com/google/leveldb/blob/1.23/table/format.h#L23-L42
- https://github.com/google/leveldb/blob/1.23/table/format.h#L95-L98

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
