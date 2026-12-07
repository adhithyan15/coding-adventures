# DB22zw Recover a checked LevelDB manifest and WALs from one held directory

Add Go `storage-leveldb-directory-recovery` for a read-only
opening pass over one caller-held LevelDB directory.

```go
type Directory interface {
    fs.FS
    ReadDir(name string) ([]fs.DirEntry, error)
}

type Limits struct {
    Manifest storageleveldbheldversionrecovery.Limits
    WAL storageleveldbwalfilerecovery.Limits
}

type Recovered struct {
    Manifest storageleveldbheldversionrecovery.Recovered
    Tables []storageleveldbtablecatalog.Table
    WAL storageleveldbwalcatalogrecovery.Recovered
    LastSequence uint64
}

func Recover(directory Directory, comparatorName string, limits Limits) (Recovered, error)
```

Recover CURRENT and its exact held manifest using the current
owning recovery adapter. Retain the detached manifest snapshot.
Stop before enumeration if manifest ownership or replay fails.
Then obtain exactly one root listing with `ReadDir(".")`.
Use each supplied entry's Name. Refuse a nil or malformed
directory entry that cannot represent a basename. Ignore entry
kind for these name catalogs. The later table reader checks
the held object's kind and declared file extent when it opens.

Bind the live tables from that listing before selecting the WALs.
Use the manifest LogNumber and PrevLogNumber in exact selection.
The first catalog refusal stops before any WAL open. Always
own and replay admitted WAL files through the caller's same held
Directory. Keep recovery errors intact, including their log identity
and phase. Retain all detached table bindings and WAL runs only
after the entire checked pass succeeds. On refusal return a zero
Recovered value. A nil directory refuses before any access.

LastSequence is the maximum of the manifest counter and the
maximum present WAL sequence. Preserve the underlying manifest
counters as observed. File-number allocation and locking, write
recovery, table structure validation, and cross-run query visibility
belong to later qualified layers. The caller keeps the directory
identity and its eligible file views stable across all stages.

Verify effect order across CURRENT, its selected manifest,
root listing, live files and selected WALs. Reproduce the
same-number temporary-file case from original LevelDB. Inject
late failures across both file and listing operations. Compare
last sequence against upstream restart and preserve all published
metadata after names and file bytes are replaced outside held
views. Qualify concurrent read-only recovery, named controls,
guided fuzz, race, actual i386, Windows compile and exact plans.

[Owning manifest recovery](DB22zm-go-leveldb-current-recovery.md)
[Checked live tables](DB22zt-go-leveldb-live-table-catalog.md)
[Owned WAL catalog](DB22zv-go-leveldb-wal-catalog-recovery.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
