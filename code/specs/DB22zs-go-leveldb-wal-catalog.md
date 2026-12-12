# DB22zs Select exact LevelDB WAL basenames for recovery

Add Go `storage-leveldb-wal-catalog`, a pure selection over one
directory listing and the manifest's log counters.

```go
type Log struct {
    Number uint64
    Name   string
}
func Select(names []string, minimum uint64, previous uint64) ([]Log, error)
```

Classify each complete basename with the checked LevelDB filename
parser. Ignore unrecognized names, non-WAL types and log number
zero. Select positive log numbers at or above minimum, and the
positive previous log number even if it is lower than minimum.

Preserve the selected basename exactly as observed, including
leading zeroes and widths below the canonical six digits. A
repeated identical selected basename is harmless and appears once.
Two distinct selected basenames with the same file number are
ambiguous. Refuse with ErrDuplicateLogNumber and a nil result.
Old unselected aliases are ignored. Return an ascending numeric
list of the exact selected identities. Empty selection returns nil
and no error. The result owns its slice and does not edit the
input listing. The package performs no IO.

Compare original LevelDB 1.23's filename classifier and numeric
selection on canonical directories. Qualify checked naming on
the original noncanonical log case that selected 1001.log and
then attempted to open 001001.log. Include leading zeros, both
counter extrema, exact previous-log admission, foreign paths and
types, duplicate aliases and input/output ownership. Run guided
fuzz, named controls, race, actual i386, Windows compilation and
the exact dependency plans.

[Filename classifier](DB22u-go-leveldb-file-name.md)
[Physical WAL reader](DB22zr-go-leveldb-wal-file-recovery.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
