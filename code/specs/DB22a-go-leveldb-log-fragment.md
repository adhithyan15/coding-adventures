# DB22a — Encode and decode a physical LevelDB log fragment

Add Go `storage-leveldb-log-fragment` for one physical record in
the LevelDB 1.23 format. Use the existing CRC-32C checksum and
shared LevelDB storage mask. Reserve the first seven bytes for
little-endian masked CRC-32C, little-endian uint16 length and the
one-byte type, followed by exactly the declared payload bytes.
Compute the checksum over type and payload.

Expose Encode and Decode with a signed block-relative offset.
Each fragment fits entirely inside one 32,768-byte block. Only
offsets with space for a complete seven-byte header are admitted.
Accept FULL, FIRST, MIDDLE and LAST as types 1 through 4, including
a zero-length fragment. Decode consumes exactly the first admitted
fragment and reports its byte width. Distinguish invalid boundary,
short input, invalid kind and checksum refusal. Parts of a stream
after the consumed fragment remain available to the caller. Return
detached payload and zero consumed width on refusal. The following
stream layers handle ordering, zero trailer padding, sequence
reassembly, complete-record size limits and recovery policy.

Compare independent wire bytes and checksums against pinned format
fixtures. Exercise all offsets around each block field boundary,
zero and maximum payload, seven remaining bytes, end-of-input
truncation, unknown types, checksum changes, trailing following
frames and object detachment. Use both recipes, race, guided
tests, mutation controls, i386 execution, Windows compilation and
exact graph qualification.

[LevelDB 1.23 log format](https://github.com/google/leveldb/blob/1.23/doc/log_format.md)
[LevelDB 1.23 physical record writer](https://github.com/google/leveldb/blob/1.23/db/log_writer.cc#L82)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
