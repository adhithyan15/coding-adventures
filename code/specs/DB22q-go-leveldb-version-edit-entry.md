# DB22q — Read one LevelDB VersionEdit wire entry

Add Go `storage-leveldb-version-edit-entry` above the checked
LevelDB varint and bounded length-prefixed field readers.
`Read(input []byte, maxFieldBytes uint32) (Entry, int, error)`
reads one entry and preserves trailing input. `Tag` is uint32
with Comparator 1, LogNumber 2, NextFileNumber 3, LastSequence
4, CompactPointer 5, DeletedFile 6, NewFile 7 and PrevLogNumber
9. Unknown tags, including the retired tag 8, return
`ErrUnknownTag`. Use compatible varint32 for tags and levels,
compatible varint64 for unsigned numbers and bounded field
borrows for byte strings.

`Entry` contains Tag, Level uint32, Number uint64, FileSize
uint64, and byte slice fields Comparator, Key, Smallest and
Largest. Fields unused by the decoded tag retain zero values.
Comparator has one bounded byte string. LogNumber,
NextFileNumber, LastSequence and PrevLogNumber each carry
one Number. CompactPointer carries Level then Key. DeletedFile
carries Level then Number. NewFile carries Level, Number,
FileSize, Smallest and Largest, in that order.

For entries carrying a level, accept only 0 through 6 and return
`ErrInvalidLevel` at the level field otherwise. A comparator
string may be empty. Each internal key wire field must contain
at least one byte. Return `ErrEmptyKey` for a decoded empty
key. Match upstream wire admission for nonempty opaque keys.
Use the existing qualified internal-key package for subsequent
approval of stored key tags, shape and ordering at the version
application boundary. The LevelDB wire layer retains the entire
range of encoded scalar fields. Defer whole-record duplicate
handling and state application to subsequent slices.

Check fields in wire order. Reuse the primitive errors and
caller-configured field cap and return a zero Entry and zero
bytes consumed on any refusal. Each returned slice is a
read-only exact-capacity borrow, so keep input stable or clone
the retained field. Decode allocates nothing and never writes
caller bytes.

Use pinned C++ VersionEdit on individual wire entries to check
the eight tags, zero/maximal scalars, levels, truncation at
every field, unknown tags, wrapped terminal bits and empty and
opaque keys. Verify consumed length and refusal precedence with
multiple concatenated entries, stable borrows and independent
caps. Run both recipes, race, vet, guided fuzz, named controls,
actual i386, Windows compilation and the exact dependency plan.

[LevelDB 1.23 VersionEdit format](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/version_edit.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
