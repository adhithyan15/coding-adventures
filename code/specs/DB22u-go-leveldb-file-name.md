# DB22u — Parse and format LevelDB file names

Add dependency-free Go `storage-leveldb-file-name` for the
LevelDB 1.23 basename vocabulary. Separate this pure string
codec from file lookup, creation and deletion. Use
`Parse(name string) (File, error)` and
`Format(file File) (string, error)`. `File` contains Kind,
Number uint64, and Variant. Export the Kind constants Log,
Table, Descriptor, Temp, Current, Lock and InfoLog, and the
Variant constants Default, LegacyTable and OldInfoLog. Support
these kinds and spellings.

- Log uses a decimal file number and .log.
- Table uses a decimal file number and .ldb, or .sst with the
  legacy table variant.
- Descriptor uses MANIFEST- followed by its decimal file number.
- Temp uses a decimal file number and .dbtmp.
- Current and Lock use the exact fixed names CURRENT and LOCK.
- InfoLog uses LOG, or LOG.old with the old information-log
  variant.

Parse decimal digits without whitespace, Unicode digits, sign
characters or an overflow past uint64. As upstream does, accept
zero and noncanonical leading zero digits while parsing an
otherwise exact spelling. Preserve the legacy table and old
information-log variants in the parsed result. Require the
complete basename to match. Return the zero File and a stable
`ErrInvalidName` on refusal.

Format file-number kinds with positive values using at least
six ASCII digits and the canonical LevelDB padding rule.
Fixed names require a zero file number. Use
`ErrInvalidNumber` for a value inconsistent with its kind.
Only the two alternate spellings admit their corresponding
non-default Variant. Refuse unknown kinds or mismatched
variants with ErrInvalidKind or ErrInvalidVariant respectively. Return an empty string on
every formatting refusal. Keep all inputs byte exact. Path
joining and manifest-pointer file contents are separate layers.

Compare canonical output and compatible parse admission with
native LevelDB 1.23, including numeric boundary spellings, long
leading-zero runs, ambiguous suffixes, cross-platform path
lookalikes and variant round trips. Run both recipes, race,
vet, guided fuzz, named controls, actual i386, Windows
compilation and the exact standalone dependency plan.

[LevelDB 1.23 filename codec](https://github.com/google/leveldb/blob/99b3c03b3284f5886f9ef9a4ef703d57373e61be/db/filename.cc)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
