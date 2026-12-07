# DB22zt Bind live LevelDB table numbers to exact table basenames

Add Go `storage-leveldb-table-catalog`. Compare a checked
manifest file version with one directory listing and return
the exact table names needed to read that version.

```go
type Table struct {
    Number uint64
    Name string
    DeclaredSize uint64
}
func Bind(version storageleveldbfileversion.Version, names []string) ([]Table, error)
```

Reject the unconfigured Version with ErrUnconfiguredVersion.
Read live file identity and size through its immutable lists.
Check live numbers in increasing numeric order. An assigned
version file numbered zero refuses with ErrZeroFileNumber.

Classify each directory basename using the qualified LevelDB
filename parser. Only .ldb or legacy .sst candidates with the
matching positive file number can witness a live table. Ignore
other types and names for files outside this version. One exact
basename is sufficient, even when it appears repeatedly in the
input. Distinct basenames for an expected number are ambiguous and
return ErrAmbiguousTable. Missing evidence returns ErrMissingTable.
Refusals return nil with no partially bound table list. Return the
exact observed name (including leading zeroes), number and
manifest-declared size, sorted by increasing file number. An empty
configured version returns nil and no error. The resolver borrows
its inputs without editing them and performs no IO.

Verify canonical and legacy suffixes, duplicates and aliases,
semantically different names with equal numbers, exact expected
file-number error order, zero numbers, full unsigned sizes,
input ownership and conformance of all seven live levels.
Reproduce original LevelDB directory behavior where a .dbtmp
of the same number masked a missing table during Open, and show
the checked result refuses that listing before any table open.
Run fuzz, model tests, named controls, race, actual i386, Windows
compilation and exact dependency plans.

[Immutable file version](DB22ze-go-leveldb-file-version.md)
[Filename classifier](DB22u-go-leveldb-file-name.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
