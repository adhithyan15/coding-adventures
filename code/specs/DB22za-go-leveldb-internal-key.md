# DB22za Encode, parse and order LevelDB internal keys

Add a standard-library-only Go `storage-leveldb-internal-key`
package for LevelDB 1.23's bytewise internal-key profile. The
internal key couples the user-key bytes to the mutation sequence
and record kind. File ranges, memtables and table seeks can use the
same representation and ordering.

```go
type Kind uint8
const Deletion Kind = 0
const Value Kind = 1
const MaxSequence uint64 = (1 << 56) - 1
type Key struct {
    UserKey []byte
    Sequence uint64
    Kind Kind
}
func Parse(wire []byte) (Key, error)
func Encode(key Key) ([]byte, error)
func Compare(left, right []byte) (int, error)
```

Wire bytes are the user key followed by eight little-endian bytes
of the packed sequence and kind. The high 56 bits store the
sequence and the low eight bits the kind. Admit empty and binary
user keys and both kinds. `Parse` refuses a key shorter than
eight bytes with `ErrTruncated` and a low kind byte outside zero
or one with `ErrKind`. It returns a zero key on refusal. A parsed
user key is a borrowed slice limited to the user-key extent.
The caller keeps the source stable while using it.

`Encode` rejects sequence overflow before kind and final
size checks. Distinguish `ErrSequence`, `ErrKind` and
`ErrKeyTooLarge`. Return nil on refusal and detached wire bytes
on success. Encode the full byte range without string conversion.
Determine a portable length before allocation.

`Compare` checks the left input before the right and returns
zero on a refusal. Valid keys sort by ascending user-key bytes,
then descending sequence and descending kind. Return -1, 0 or 1.
At the same sequence, the value sorts before the deletion. A
comparator for a different user-key ordering can be layered over
this wire representation in a separate slice.

Compare parsed fields, exact wire output and the sign of order
with original LevelDB 1.23 `ParseInternalKey`,
`AppendInternalKey` and `InternalKeyComparator`. Cover every
kind byte, truncation, raw binary/prefix keys, the sequence
endpoints and collisions, compare transitivity, source ownership,
guided fuzz, mutation controls, race, actual i386, Windows
compilation and the exact build plans.

[LevelDB 1.23](https://github.com/google/leveldb/tree/99b3c03b3284f5886f9ef9a4ef703d57373e61be)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
