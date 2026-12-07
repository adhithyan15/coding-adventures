# DB22zza Resolve snapshot visibility from a LevelDB table lower bound

Add Go `storage-leveldb-table-point`. Keep internal-key
visibility separate from table ownership and multiple-run
search. A checked LevelDB table can serve as the entry source.

```go
type Source interface {
    LowerBound(key []byte) (storagesstrestartblock.Entry, bool, error)
}
type Kind uint8
const (
    Missing Kind = iota
    Value
    Deleted
)
type Result struct {
    Kind     Kind
    Sequence uint64
    Value    []byte
}
func Lookup(source Source, userKey []byte, snapshot uint64) (Result, error)
```

The source must implement the LevelDB bytewise internal-key
lower bound. Reject a nil source with ErrNilSource. Construct
the probe with the original internal-key codec, the requested
snapshot sequence and value kind. Propagate an invalid sequence
before calling the source. Call its lower bound once and preserve
the first error. An absent entry returns the zero Missing result.

Parse an admitted entry's internal key. Propagate a malformed
entry. Check that the observed key does not precede the probe
in internal-key order. Refuse an inconsistent source with
ErrEntryBeforeProbe. A different user key returns Missing.
A same-user deletion returns Deleted and its actual sequence
with no value. A same-user value returns Value and its actual
sequence with detached bytes. Preserve the distinction between
a value with empty payload and a tombstone. Return a zero result
on any refusal.

Verify operation and visibility cases including same-sequence
deletion/value ordering, missing next key and empty binary keys.
Check no source call on invalid sequence, first error retention,
exact one call for admitted probes, malformed and inconsistent
answers, and detached outputs. Compare visibility against original
LevelDB reads on files with versions spanning data blocks.
Maintain fuzz, named controls, race, actual i386, Windows build
and exact dependency plans.

[Table-wide lower bound](DB22zz-go-sst-table-lower-bound.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
