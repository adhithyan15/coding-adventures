# DB22zx Hold an exact LevelDB table at its declared extent

Add Go `storage-leveldb-live-table-open`. Bind the live table
reported by manifest recovery to one regular held file before
any SSTable structure is read.

```go
func Open(directory fs.FS, binding storageleveldbtablecatalog.Table) (*storageleveldbdatafileopen.File, error)
```

Use the checked data-file opener with the exact table basename,
Table kind and positive expected number. Preserve its errors.
Compare its captured regular-file size with the manifest's
unsigned declared extent. Convert the checked nonnegative
signed size to unsigned for equality. Return the held file on
equality, with ownership transferred to the caller. A mismatch
closes the file once and returns ErrDeclaredSizeMismatch,
preserving that error if cleanup also fails. Never read a
byte during this operation, and never close the borrowed directory.

Keep the exact .ldb or legacy .sst spelling. A manifest extent
above the signed host range cannot match a held file. Zero
extent is comparable and permits the later SST format reader to
apply its own minimum length. File size validation and structural
admission belong to distinct layers, enabling checked reads and
future cache or compaction clients to reuse the held identity.

Use independent exact open/stat/close/refusal effect tests,
including alias and identity mismatch, zero and signed extents,
a full unsigned declared size, short or extended actual data,
and real original LevelDB tables. Verify distinct read/close
ownership after directory movement. Maintain fuzz, named
controls, race, actual i386, Windows compilation and exact plans.

[Checked live tables](DB22zt-go-leveldb-live-table-catalog.md)
[Held data file](DB22zu-go-leveldb-data-file-open.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
