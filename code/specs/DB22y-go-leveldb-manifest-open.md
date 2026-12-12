# DB22y Open the CURRENT-selected LevelDB manifest

Add `storage-leveldb-manifest-open` over the checked CURRENT reader.
Accept a caller-held `io/fs.FS` rooted at a database directory.
The package opens at most two basenames. Its output is the owned
descriptor view selected by one successful CURRENT observation.

```go
func Open(directory fs.FS) (*Manifest, error)
func (m *Manifest) Pointer() storageleveldbcurrentpointer.Pointer
func (m *Manifest) Size() int64
func (m *Manifest) ReadAt(dst []byte, offset int64) (int, error)
func (m *Manifest) Close() error
```

A nil directory returns `ErrNilDirectory` before any operation. Open
the literal `CURRENT`, stat that already-open file, require a regular
file with `io.ReaderAt`, and pass its stat size to the checked CURRENT
reader. Close it exactly once before going further, including on a
stat, type, validation or read refusal. Preserve the first operation's
error identity when cleanup also fails. When CURRENT admission succeeds
and its close fails, return that close error and stop.

Open the exact basename in the decoded pointer. Preserve its spelling,
including leading zeroes. Never synthesize a name from its number,
resample CURRENT, read another file or list the directory. Stat the
manifest's already-open handle, require a regular file with
`io.ReaderAt` and nonnegative size, and transfer ownership only after
these checks. Close a refused manifest exactly once and preserve the
primary failure. Both phases expose distinct sentinels for a nonregular
file and missing `ReaderAt`; the descriptor's negative size has its
own sentinel. Pass through errors from open, stat, CURRENT and close.
Return a nil manifest on every refusal.

`Pointer` and `Size` report the admitted pointer and its stat extent
and remain readable after close. A nil or zero manifest reports empty
metadata. `ReadAt` delegates exact request and result to the held
file and leaves extent policy to the bounded replay reader. A nil,
zero or closed manifest returns zero and `fs.ErrClosed` without I/O.
`Close` makes the view closed before release, calls the held file's
close once and returns its first result on repeated calls. On a nil
or zero manifest, `Close` succeeds. Copies share ownership. Readers
can perform concurrent `ReadAt` calls as permitted by `io.ReaderAt`;
the owner calls `Close` after they finish. The caller provides stable
bytes for the selected extent and keeps its directory view usable
until `Open` returns.

Use one ordered trace model to exercise each open/stat/read/close cut,
both cleanup precedence cases, exact alternate spellings, no I/O past
a refusal and empty manifests. Use a real held `os.Root` FS view to
show file identity after CURRENT switches, aliases with the same
number and a moved database directory. Compose the returned view with
the qualified manifest parser in tests. Verify both build recipes,
race, guided models, named controls, actual i386, Windows compilation
and the exact dependency plan. Version application and coherent
database open follow as distinct work.

[CURRENT checked read](DB22w-go-leveldb-current-read.md)
[Manifest log replay](DB22x-go-leveldb-manifest-replay.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
