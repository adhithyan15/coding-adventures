# DB22zb Qualify LevelDB file-range metadata

Add Go `storage-leveldb-file-range` over one decoded VersionEdit
new-file entry and the checked bytewise internal-key package.
A file declaration carries level, number, size and its inclusive
smallest and largest internal keys. Keep file-set application
and level overlap policy with their later owners.

```go
func New(entry storageleveldbversionedit.NewFile) (File, error)
func (f File) Entry() storageleveldbversionedit.NewFile
func CompareSmallest(left, right File) (int, error)
func Overlaps(left, right File) (bool, error)
```

Reject levels outside zero through six with `ErrLevel`. Qualify the smallest internal
key, then the largest internal key. Preserve the original codec
error for either boundary. Refuse a smallest key that sorts after
the largest with `ErrInvertedRange`. Admitted keys are detached
from the input and preserved exactly, including raw binary user
bytes. Preserve exact uint64 file number and size. The declaration
does not prove file existence, nonzero size or allocator validity.

`Entry` returns a detached copy. The zero File returns a zero
entry and causes `ErrUnconfigured` from the comparison helpers.
`CompareSmallest` follows LevelDB's version-builder order by
smallest internal key, then ascending file number. The callers
compare within a level, so the level does not order entries.
`Overlaps` compares inclusive internal-key intervals, including
when only a boundary equals. The operands may come from different
levels. Both helpers leave the inputs stable and produce zero
results on refusal. A File is immutable and shareable between
goroutines.

Check exact original comparison, tie-break and interval decisions
on valid fixtures. Exercise left and right boundary refusals,
same user key with different sequence and kind, point ranges,
touching ranges, binary and empty keys, exact uint64 equality,
detached constructor/getter buffers, parallel readers, actual
i386, Windows builds, guided inputs, controls and exact plans.
The later version builder uses this contract to admit file
versions, sort additions and enforce level-specific overlap rules.

[Internal key format](DB22za-go-leveldb-internal-key.md)
[VersionEdit declarations](DB22r-go-leveldb-version-edit-record.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
