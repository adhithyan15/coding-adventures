# DB22zd Prepare LevelDB file declarations for one VersionEdit

Add Go `storage-leveldb-version-file-edit` over checked VersionEdit
decoding and file-range qualification. Prepare a detached patch of
file deletions and additions for one manifest record. The version
owner can then resolve the complete patch against its prior state.

```go
func Prepare(edit storageleveldbversionedit.Edit) (Patch, error)
func (p Patch) Deleted() []storageleveldbversionedit.DeletedFile
func (p Patch) Added() []storageleveldbfilerange.File
```

Validate all deletion levels in input order before inspecting new
files. Return `ErrDeletionLevel` for an invalid deletion level.
Admit levels zero through six and exact unsigned file numbers.
Normalize deletions to the LevelDB set order by level, then number.
Retain a pair once when repeated. A number at a different level
represents a different pair.

Validate each addition in its original order through the checked
file-range constructor. Propagate its exact error on refusal.
Keep admitted additions in original order, including repeated
numbers and exact duplicate observations. File identity resolution
belongs to version application, where a move between levels can be
qualified against the prior state. Scalar metadata and compaction
pointers remain separate projections.

On any refusal return a zero, empty patch. A successful patch owns
both slices and every admitted file boundary. Neither the input
edit nor an output accessor can change an earlier patch. Empty
deletion and addition accessors return nil. A fully admitted patch
can be copied by value and read concurrently.

Verify detached constructor/accessor slices and file keys, exact
deletion ordering, additions and repetitions, empty patches,
uint64 endpoints, error precedence and no partial publication.
Compare decoded well-formed VersionEdit cases with original
LevelDB's deletion set and addition vector, and independently
qualify malformed fields before version application. Run bounded
properties, fuzz, race, named controls, actual i386, Windows
compilation and the exact build plans.

[VersionEdit wire declarations](DB22r-go-leveldb-version-edit-record.md)
[Checked file ranges](DB22zb-go-leveldb-file-range.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
