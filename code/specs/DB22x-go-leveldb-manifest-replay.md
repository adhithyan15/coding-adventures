# DB22x — Replay checked LevelDB manifest records

Add Go `storage-leveldb-manifest-replay` above the bounded
LevelDB log replay reader and detached VersionEdit decoder.
`New(reader io.ReaderAt, fileSize int64, maxRecordBytes int,
maxEntries int, maxFieldBytes uint32) (Reader, error)` validates
the known file view and caps without reading. Propagate the
replay reader's original configuration errors. Refuse a
negative entry limit using the VersionEdit decoder's original
sentinel. Begin replay at byte zero.

`(*Reader).Next() (Record, bool, error)` returns the next
detached VersionEdit and its physical starting offset. Record
contains `Offset int64` and `Edit` from the VersionEdit module.
The caller serializes use and retains a stable file view. The
zero Reader is exhausted.

Any corruption reported by the lower log reader stops the
manifest before another edit is exposed. Retain the first
report in a typed `CorruptionError` with `Report` of the lower
log type. Expose `ErrLogCorruption` through the typed error.
A report has priority over a record or device error returned
by the same lower Next call. The lower log call may observe
additional blocks while locating an item. The manifest reader
never issues another lower call once it has a sticky error.
A wire decoding error or source error also stops replay at
that call and retains its exact identity. Every refusal returns
a zero record and false.

Check valid records in wire order and retain LevelDB 1.23's
quiet handling of final torn fragments and incomplete logical
tails. Normal exhaustion is sticky and quiet. Preserve exact
offsets, detach record fields, and read no further than needed
to return an already completed clean record. Keep VersionSet
ordering, comparator agreement and required checkpoint
metadata in a future stateful layer.

Compare complete log sequences against actual pinned LevelDB
log and VersionEdit readers, including split records, first
corruption that precedes a visible record, malformed late
VersionEdit fields and quiet torn tails. Verify source fault
identity, reporting precedence, both entry/field limits and
single-call read boundaries. Run both recipes, race, vet,
guided fuzz, named controls, actual i386, Windows compilation
and the exact dependency plan.

[LevelDB 1.23 manifest recovery](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/version_set.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
