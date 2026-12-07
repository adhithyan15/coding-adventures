# DB21e — Frame an SST block with a checked uncompressed trailer

Add a standalone Go codec for a block payload and its five-byte trailer. The
stored bytes are the opaque payload, one compression-type byte and a
four-byte little-endian checksum. This slice admits only type 0
(uncompressed) and at most 1,048,576 bytes of payload. Permit a zero-byte
payload. A trailer can frame any bytes within that profile, including an
encoded data block, an index block or metadata.

Compute the Castagnoli CRC-32C over the payload followed by the type byte using
`storage-crc32c`. Rotate the result right by 15 bits and add `0xa282ead8`
modulo 2^32. Check the framed length before reading the trailer, refuse
unsupported types, then compare the stored checksum with the calculated
one. Return distinct typed errors for short input, excess payload, unsupported
type and a bad checksum. Encoding and successful decoding return detached
bytes. Failed decoding returns no payload.

Treat the wire bytes as the uncompressed trailer defined by LevelDB release
1.23, within the size limit above. Table handles, indexes, file layout,
publication and compressed blocks are separate contracts.

Check exact independent bytes against Go's standard Castagnoli checksum and
the pinned trailer format. Exercise zero-length and maximum payloads, every
short extent, unsupported types with matching checksums, and one-bit changes
to the payload, checksum and type. Keep portable golden vectors and cover
fuzz, race, negative controls, both build recipes, Linux/386 execution,
Windows compilation and the exact local dependency graph.

References:
- https://github.com/google/leveldb/blob/1.23/table/table_builder.cc#L177-L191
- https://github.com/google/leveldb/blob/1.23/util/crc32c.h#L18-L42
- https://github.com/google/leveldb/blob/1.23/table/format.h

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
