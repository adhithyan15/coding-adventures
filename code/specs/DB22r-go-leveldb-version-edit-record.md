# DB22r — Decode a detached LevelDB VersionEdit record

Build Go `storage-leveldb-version-edit` using the checked
single-entry reader. `Decode(input []byte, maxEntries int,
maxFieldBytes uint32) (Edit, error)` reads the entire bounded
record without mutating input. Reject negative entry caps with
`ErrInvalidEntryLimit`. An empty record is an empty edit, and
a zero cap admits only an empty record. Use `ErrTooManyEntries`
before reading another entry after reaching a nonnegative cap.
Reject any malformed trailing input within the entry budget and
propagate the checked reader's original error. On any refusal
return the zero Edit.

Give comparator and each of the four singleton counters explicit
presence flags, so an encoded empty comparator and a zero
counter retain their presence. The last appearance of each
singleton wins. Preserve each compact pointer and each new file
in wire order, including repeats. Deduplicate deleted files by
the pair of level and file number, then return them sorted by
ascending level and numerical file number. Use the pinned
LevelDB fresh-object decoder as the reference.

Expose `Edit` with Comparator `OptionalBytes`, LogNumber,
PrevLogNumber, NextFileNumber and LastSequence as
`OptionalNumber`, and CompactPointers, DeletedFiles and NewFiles
as slices of their corresponding singular types. The optional
types provide Present and Value fields, with []byte and uint64
values respectively. Each repeated type provides Level. A
CompactPointer provides Key. DeletedFile and NewFile provide
Number. NewFile also provides FileSize, Smallest and Largest.

Own all returned key and comparator bytes. Bounds apply as
entries arrive, including duplicate singleton or deletion
entries. Copies can be deferred until all declarations have
passed because the entry reader returns checked borrows. Keep
runtime version policy, key validation/order and file-extent
admission with the future version-state layer.

Compare duplicate and mixed-tag histories and detached results
with native LevelDB. Test field and entry caps including max-int
configuration on actual i386, valid early entry plus late error,
all-zero singleton presence, duplicate deletion order and
compaction pointer ordering. Run both recipes, race, vet, guided
fuzz, named controls, Windows compilation and exact graph checks.

[LevelDB 1.23 VersionEdit reader](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/version_edit.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
