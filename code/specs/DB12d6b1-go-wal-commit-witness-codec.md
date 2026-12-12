# DB12d6b1 — Encode a Go WAL commit witness

The optional witness records the identity of an immediately preceding
commit. Later packages qualify the containing slot and the append
order that give the witness its recovery meaning.
[Witness design](DB12d6b-go-wal-commit-witness.md) · [WAL records](DB12a-go-wal-record.md) · [Record frame](DB10b-storage-record-frame.md)

Add the Go package `storage-wal-commit-witness`.

```go
type Witness struct {
    LSN       uint64
    TxID      uint64
    CommitLSN uint64
}

func Encode(witness Witness) ([]byte, error)
func Decode(frame []byte) (Witness, error)
```

Use the existing DBRF version-one frame for a 28-byte payload. Byte
zero equals 4 and bytes one through three equal zero. Store the
witness LSN at bytes four through eleven, the transaction ID at
twelve through nineteen and the commit LSN at twenty through
twenty-seven. All three use unsigned 64-bit little-endian encoding.

Encode checks the witness rank first, transaction ID second and
commit rank third. Identifiers are in 1 through 9,007,199,254,740,991.
The commit rank is exactly one less than the witness rank.
Use `ErrLSN`, `ErrTxID` and `ErrCommitLSN` for the three fields.
Return detached frame bytes and nil on success or nil bytes and
the first error on refusal.

Decode preserves the exact lower frame error. Then require exactly
28 payload bytes with `ErrPayloadSize`, the kind with `ErrKind`
and zero reserved bytes with `ErrReserved`. Apply the same field
validation as Encode. Refusals return the zero witness. The legacy
WAL record and slot codecs remain on their existing contract.

Compare output with an independent byte serializer and CRC-32C.
Exercise every field and first-error combination, each byte boundary,
single-bit frame damage, rank overflow and detached output. Check
the exact legacy kind refusal for a valid witness frame. Run both
lists, race, vet, guided inputs, 386 and clean controls for ignoring
the adjacent rank or accepting a nonzero reserved byte.

## Local verification

Commit `bae777ed852` matched 729 independent encoder decisions and 52,488
crossed decoder cases using separate payload serialization and CRC-32C.
All 352 frame bit flips and every truncation retained lower error
identity. The legacy record and page codecs refused the valid witness
with their existing kind error. Both command lists reached 100%
statement coverage. Race, vet, tidy, 386, 100,000 guided inputs and
both clean controls passed. The build graph retained 6,065 existing
package rows and 6,064 Linux recipes while adding the codec and its
three expected dependency edges.
