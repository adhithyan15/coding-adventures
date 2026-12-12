# DB22zzb Compare immutable LevelDB file boundaries without copying

Extend Go `storage-leveldb-file-range` so the later per-level
point planner can compare a key with a validated file range
without copying either manifest endpoint.

```go
func (file File) CompareUserBounds(user []byte) (toSmallest int, toLargest int, err error)
func (file File) CompareLargestKey(probe []byte) (int, error)
```

CompareUserBounds returns the bytewise comparison of user
against the smallest boundary's user bytes, then against the
largest boundary's user bytes. Encoded sequence and kind do not
participate. Preserve signed -1, zero and +1. Empty user keys,
binary keys and two boundaries of the same user key are
well-defined. CompareLargestKey compares the file's largest
internal key with the supplied internal key, using the checked
LevelDB codec and preserving its exact probe refusal.

Both operations first refuse the zero File with ErrUnconfigured
and zero outputs. Borrow the caller's bytes for the duration of
the call and use the File's existing private immutable keys.
Do not allocate, expose or edit boundary bytes. Preserve the
existing behavior of New, Entry, Metadata and Overlaps.

Compare with original manifest boundary bytes and LevelDB
internal order. Cover same-user descending sequences, prefix
ties, both kinds, leading zeroes, malformed probe data and
concurrent readers. Check nonallocating operations and retained
file ownership. Maintain fuzz, named controls, race, actual i386,
Windows compilation and exact reverse dependency plans.

[Manifest file range](DB22zb-go-leveldb-file-range.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
