# DB22zn Decode LevelDB WAL WriteBatch records in Go

Add a transport-independent Go `storage-leveldb-write-batch`
package. It decodes one complete logical WAL record using the
LevelDB 1.23 WriteBatch wire format.

```go
type Kind uint8
const (
    Delete Kind = 0
    Put Kind = 1
)
type Operation struct {
    Kind Kind
    Key []byte
    Value []byte
}
type Batch struct {
    Sequence uint64
    Operations []Operation
}
func Decode(wire []byte, maxOperations int, maxFieldBytes uint32) (Batch, error)
```

Return ErrInvalidOperationLimit before interpreting wire when
maxOperations is negative. Require the 12-byte header, returning
ErrTruncatedHeader on a short input. Read the raw sequence as
little-endian uint64 and declared count as little-endian uint32.
Reject a declared count over maxOperations with ErrTooManyOperations
before reading any operation. Compare in an unsigned width safe
on i386. Do not reserve allocation based solely on an untrusted
count.

Read tags in wire order. Enforce maxOperations before consuming a
next tag beyond the configured cap. Reject any tag other than zero
and one with ErrUnknownKind. Read the key via the existing
LevelDB bounded length-prefixed field reader. For Put, read its
value the same way. Return each field reader's exact error.
Delete has nil Value. Empty keys and Put values are admitted.
At exact input exhaustion match the actual operation count to
the header, returning ErrCountMismatch otherwise. Structural
errors encountered within the configured limit take precedence
over a final count mismatch. An empty batch with count zero is
valid. For every refusal, return zero Batch. On success all
operation data is detached and each later Decode is independent.

Preserve the raw uint64 sequence. A later replay package qualifies
the 56-bit LevelDB internal-key sequence and sequence range before
applying any operation. Use original LevelDB 1.23 WriteBatch
Iterate and wire builders for accepted batches, order, exact byte
fields and compatible refusal classes. Separately qualify configured
bounds, malformed or oversized count, ordered error precedence,
retained ownership, fuzz, mutations, race, actual i386, Windows
compilation and exact dependency plans.

[WAL transport](DB22m-go-leveldb-log-replay-stream.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
