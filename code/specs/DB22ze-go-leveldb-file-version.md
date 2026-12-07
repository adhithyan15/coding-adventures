# DB22ze Assemble an immutable LevelDB file version

Add Go `storage-leveldb-file-version` over the checked per-level
file snapshots. A version owns one immutable ordered list for each
of LevelDB's seven levels and a lookup by live file number.
The version carries file metadata only. Manifest scalars and
compaction state have separate owners.

```go
func New(levels []storageleveldblevelfiles.List) (Version, error)
func (v Version) Level(level uint32) (storageleveldblevelfiles.List, bool)
func (v Version) Find(number uint64) (storageleveldbfilerange.File, bool)
```

Process the supplied level snapshots in input order. Refuse an
unconfigured list with `ErrUnconfiguredLevel`. Refuse a repeated
level with `ErrDuplicateLevel` before visiting its files. Within
each admitted list, walk the verified order and require each
number to identify just one file across the version. Refuse a
duplicate live number with `ErrDuplicateFileNumber`. Preserve
every unsigned file number, including zero. This admits a
checked file set and does not establish allocator validity.

Omitted levels are configured empty lists. A nil input therefore
creates a configured empty version. Keep each supplied level's
existing order and every detached File value. Own any lookup
storage independently of the caller's slice. A successful version
can be copied by value and shared by goroutines. Return the
zero version on refusal. The zero version has no configured
level and no indexed files. A level outside zero through six is
absent. A missing number returns the zero File and false.

A valid table move can preserve its number while moving between
levels in a later edit application. The assembled snapshot must
contain at most one active descriptor for that number. Qualify
that invariant independently before introducing mutable commit,
retired file lifetime or concurrent readers of successive versions.

Compare valid mixed-level snapshots with original LevelDB 1.23
VersionSet recovery. Exercise permuted input levels, omitted
levels, reverse order, number boundaries, conflicting numbers,
unconfigured inputs, ownership, concurrent reads and bounded
models. Run guided fuzz, mutation controls, race, actual i386,
Windows compilation and exact build plans.

[Checked level snapshots](DB22zc-go-leveldb-level-files.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
