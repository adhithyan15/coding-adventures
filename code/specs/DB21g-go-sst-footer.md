# DB21g — Store the SST metaindex and index handles in a fixed footer

Add a standalone Go codec for the 48-byte canonical table footer used by
LevelDB release 1.23. Pack one metaindex handle and one index handle as
consecutive canonical block handles, then zero-pad to byte 40. Append the
64-bit magic value `0xdb4775248b80fb57` in little-endian order. Encoding
uses and preserves the admitted block-handle profile, including its
all-ones unset sentinel refusal.

Decode only an exact 48-byte slice. Verify the magic, parse both handles
within the first 40 bytes, and require every remaining byte of that prefix
to be zero. Preserve typed lower handle errors with field context, and
expose distinct typed failures for invalid footer length, magic and
padding. Failure returns a zero result. The decoder copies no input bytes
because its result contains only scalar handles. Encoding returns detached
bytes. No file extent, overlap or trailer checks are done at this layer.

Verify the exact wire bytes using a pinned independent model, both maximum
handle widths, leaving no padding, mixed lengths, every mutated
padding or magic byte, truncated and overflowing handles restricted to
the payload span, unset fields, and invalid total size. Use portable
goldens with decimal strings for full-width offsets and sizes, guided fuzz,
race, mutation controls, both recipes, Linux/386 execution, Windows
compilation and the exact Go dependency graph.

References:
- https://github.com/google/leveldb/blob/1.23/table/format.cc#L30-L59
- https://github.com/google/leveldb/blob/1.23/table/format.h#L43-L78

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
