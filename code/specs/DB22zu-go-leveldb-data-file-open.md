# DB22zu Hold an exact selected LevelDB data file

Add Go `storage-leveldb-data-file-open`. Share the file ownership
boundary between LevelDB WAL replay and reading the live tables
selected by a recovered manifest.

```go
func Open(directory fs.FS, name string, kind storageleveldbfilename.Kind, number uint64) (*File, error)
func (file *File) Name() string
func (file *File) Size() int64
func (file *File) ReadAt(dst []byte, offset int64) (int, error)
func (file *File) Close() error
```

Check the directory for nil first. Then admit only a parsed
WAL or table basename with a positive number and the exact
specified kind and number. Retain the input spelling. Canonical,
legacy .sst and zero-padded aliases are valid if their identity
matches. Reject malformed and inconsistent identity before using
the directory. The only operation on the directory is one
`Open` of the exact original name. The directory remains borrowed.

Preserve the first open or stat error. A successful open must
supply a file. Inspect that held file once using Stat, then check
non-nil file information, regular kind, ReaderAt support and a
nonnegative size, in that order. Return typed errors for each
failed check. Close once on any failure after acquiring a
file, preserving the first error. Never read a byte during Open.
Capture the admitted size and name for the lifetime of File.

All File copies share one underlying owner. File supports
concurrent ReaderAt calls. Close waits for already performing
reads before closing once, and all later reads return
`(0, fs.ErrClosed)` without delegating. Preserve the first close
result across concurrent and repeated close calls. The name and
size remain accessible after Close. The nil and zero values
have empty metadata, refuse reads and close cleanly.
File content and extent must remain stable while in use.
Keep upper extent policies with the WAL and table readers.

Verify exact operation order, regular-file identity, nil and
negative results, duplicate ownership, concurrent close and a
read held across Close. Use a real directory that is renamed
and a selected file that is replaced at its former pathname.
Exercise native and legacy table spellings, selected WAL aliases
and full unsigned identity. Maintain unit/model and guided fuzz
tests, named mutation controls, race, actual i386, Windows build
and exact dependency plans.

[WAL catalog](DB22zs-go-leveldb-wal-catalog.md)
[Table catalog](DB22zt-go-leveldb-live-table-catalog.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
