# DB22zh Track LevelDB manifest compaction pointers

Add Go `storage-leveldb-compaction-pointers` over checked
VersionEdit and LevelDB internal keys. LevelDB remembers where a
background compaction last stopped. The manifest may replace any
of seven per-level internal-key pointers as recovery advances.

```go
type Pointers struct { /* private immutable state */ }
func (p Pointers) Apply(edit storageleveldbversionedit.Edit) (Pointers, error)
func (p Pointers) At(level uint32) ([]byte, bool)
```

The zero value has no pointers. Read compaction declarations
in their decoded record order. For each declaration check level
zero through six, then check the complete internal-key wire
with the qualified parser. Return `ErrLevel` for an invalid
level and preserve the exact key parser error. Any refusal
returns the original snapshot. Every accepted declaration
replaces its level, so the final occurrence wins. Preserve
exact wire bytes and leave earlier snapshots untouched.

Ignore scalar metadata and file declarations. An absent level
or index beyond six returns nil and false from At. A present
entry returns a detached copy and true. Caller changes to an
input edit or accessor slice cannot change a published value.
The owner can use copies concurrently and preserve a prior
snapshot while building a new one.

Compare ordered declarations, overwrite and retained levels
with original LevelDB 1.23 manifest snapshot output. Include
empty edits, repeated declarations and unrelated VersionEdit
fields. Use separate checked-model tests for invalid levels
and malformed wire, including a late refusal. Verify ownership,
bounded property checks, guided fuzz, race, mutation controls,
actual i386, Windows compilation and exact dependency plans.

[VersionEdit records](DB22r-go-leveldb-version-edit-record.md)
[Internal keys](DB22za-go-leveldb-internal-key.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
