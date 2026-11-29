# DB12d6b2b2 — Scan the physical WAL ranks before witnessed append

Admit a fixed-width reservation containing both legacy records and
optional commit witnesses. Count each physical entry in the rank
sequence. Preserve the first vacancy or malformed slot and prove that
later pages are vacant before an append can use the suffix.
[Entry decoder](DB12d6b2b1-go-wal-witness-entry.md) · [Legacy scan](DB12b2-go-wal-scan.md)

Add the Go package `storage-wal-witness-scan`.

```go
type Result struct {
    Entries  []storagewalwitnessentry.Entry
    Tail     storagewalscan.TailKind
    TailPage int64
    Cause    error
}

func ScanPages(pages [][]byte) (Result, error)
```

Scan in input order, starting at LSN 1. Treat zero input pages as
a full reservation with zero entries and tail page zero. Require
later page widths to match the first width with the exact legacy
`ErrPageWidthMismatch` error. Decode the next page with the entry
decoder and preserve a first-page `ErrPageSize` directly.

A present entry must have the next physical rank with the legacy
`ErrSequence` error. Read the rank from its active record or witness
field. A witness must immediately follow a legacy Commit with the
same transaction ID and its cited commit rank. Use `ErrWitnessLink`
on that grammar refusal. Appending a witness advances the next
physical rank by one. A valid legacy Commit may occur without a
witness.

An absent entry starts a Vacant tail. A malformed page starts a
Damaged tail and retains the decoder's error as its cause. Every
following page must decode as vacant. Return the exact legacy
`ErrPageAfterTail` on a later occupied or malformed page. A full
reservation has its tail page at the input length. Hard errors
return the zero result. Entries own their record images. The
separate recovery scanner will qualify a surviving witness after
damage. Appending requires the admitted prefix and a clean suffix.

Compare the physical ordering with a finite independent sequence
oracle and verify legacy-only parity. Exercise a missing or wrong
predecessor, a witness after a damaged slot, unknown tag, duplicate
or skipped ranks, simultaneous wrong rank and transaction, occupied
after vacancy, page width precedence and detached record images.
Run both lists, race, vet, tidy, 386, guided inputs and clean
controls for accepting a wrong witness predecessor or scanning an
occupied page past the first tail.

## Local verification

Commit `715f4f5f419` matched 11,111 independently enumerated
physical sequences, including exact parity in 4,681 legacy-only
sequences. The oracle compared typed errors, owned image bytes,
physical ranks and first-tail state. Both command lists reached
100% statement coverage. Race, vet, tidy, Linux/386, Windows/amd64
compilation, 100,000 Go fuzz executions and both named controls
passed. Discovery preserved 6,071 package rows and 6,070 Linux
recipes and added eight expected edges.
