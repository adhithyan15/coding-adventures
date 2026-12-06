# DB22o — Encode and decode LevelDB 1.23 manifest varints

Add dependency-free Go `storage-leveldb-varint` for the two
unsigned wire widths used by LevelDB 1.23 manifest fields.
`Append32(dst []byte, value uint32) []byte` and
`Append64(dst []byte, value uint64) []byte` append canonical
unsigned base-128 bytes. Use the standard library's existing
canonical encoder. Preserve the target prefix with normal Go
append capacity and ownership behavior.

`Decode32(src []byte) (uint32, int, error)` and
`Decode64(src []byte) (uint64, int, error)` return the value
and consumed byte count for one encoded value, with trailing
bytes left to the caller. Match upstream's 5-byte and 10-byte
limits and LevelDB's loose terminal payload handling. A
terminating byte may retain excess high bits in the final byte.
Discard those excess bits in the result's width, as the upstream
unsigned shifts do. Accept a non-minimal representation when
a terminating byte is within the width limit.

On refusal return zero value and zero consumed bytes. Use
`ErrTruncated` when input ends before a terminator and before
the byte limit. Use `ErrTooLong` when the final permitted byte
still has a continuation bit. Decoding inspects at most the
width limit, allocates nothing and leaves source bytes intact.
Use this permissive vocabulary explicitly in the bounded
manifest layer. Keep the existing canonical SST block handles
and restart-block behavior unchanged.

Compare with pinned LevelDB's native encoder and decoder on
every terminal value at each width, non-minimal spellings,
all canonical width boundaries, randomized values and malformed
prefixes. Verify consumed widths, copied prefixes, truncated
and excessive widths, and zero-allocation decoding. Run both
recipes, race, vet, guided fuzz cases, mutation controls,
actual i386, Windows compilation and the exact standalone
dependency plan.

[LevelDB 1.23 coding primitives](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/util/coding.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
