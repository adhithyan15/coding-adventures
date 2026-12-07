# DB22zc Qualify one sorted LevelDB level snapshot

Add `storage-leveldb-level-files` over the checked Go file-range
metadata. A snapshot owns the ordered slice of immutable file
metadata for one LevelDB level. Reuse it when applying version
changes and when selecting candidate tables for a read.

```go
func New(level uint32, files []storageleveldbfilerange.File) (List, error)
func (l List) Level() (uint32, bool)
func (l List) Len() int
func (l List) At(index int) (storageleveldbfilerange.File, bool)
```

Refuse an invalid selected level first with `ErrLevel`. Admit zero
through six, including empty configured lists. Check the supplied
entries in order. An unconfigured file returns the file-range
`ErrUnconfigured`. Check its declared level, then require its file
number to be unique within the list. Use `ErrWrongLevel` and
`ErrDuplicateFileNumber` respectively. Admit file metadata values
already qualified by the file-range constructor. A number of zero
is representable here.

Clone the input slice before sorting by the verified smallest-key
and file-number order. The caller's order and entries stay intact.
Permit level-zero ranges to intersect. For each higher level, refuse
an inclusive overlap between consecutive sorted files with
`ErrOverlappingFiles`. Check overlapping ranges only after every
file passes the identity checks. Return an unconfigured zero list
on refusal. Keep upper-level nonoverlap as an explicit admission
rule, including equal internal boundary keys.

Report no level for a zero List, a length of zero and absent
positions. A configured list reports its level even when empty.
Valid index reads return the checked immutable file; negative or
out-of-range indices are absent. The admitted snapshot and File
values may be shared by concurrent readers. List construction
does not commit a new version or allocate a file number.

Verify arbitrary input orders, exact key/number ties, duplicate
numbers with nonadjacent ranges, level mismatch, inclusive overlap,
disjoint ranges on one user key with different sequences, caller
slice mutation and parallel readers. Compare valid native versions
with original results and use an independent explicit overlap model
for malformed private-state cases. Run fuzz, property checks, named
controls, race, actual i386, Windows compilation and the exact plans.

[Checked file ranges](DB22zb-go-leveldb-file-range.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
