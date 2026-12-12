# DB12d6b2c1 — Plan a physically ranked witnessed WAL transaction

Reserve space for the entire transaction and its witness before
any writes. Reuse the established transaction grammar and full
page-image admission. Keep each record's physical rank in the
opt-in WAL, including ranks occupied by earlier witnesses.
[Mixed scan](DB12d6b2b2-go-wal-witness-scan.md) · [Witness frame](DB12d6b1-go-wal-commit-witness-codec.md) · [Legacy preparation](DB12c2c3a-go-wal-prepare-commit.md)

Add the Go package `storage-wal-witness-prepare`.

```go
type Plan struct {
    Records []storagewalrecord.Record
    Witness storagewalcommitwitness.Witness
}
func Prepare(log, data storagepagelayout.Layout, prefix []storagewalwitnessentry.Entry, txID uint64, images []storagewalpreparecommit.PageImage) (Plan, error)
```

The caller supplies the complete, stable entry prefix from a
successful mixed scan. The later writer checks the scan disposition
before calling Prepare. Preserve the first legacy log/data layout
error. Then require space for Begin, every image, Commit and the
adjacent witness. Count every physical prefix entry, including
witnesses. Preserve the legacy `ErrInsufficientSlots` error and use
subtraction before comparing the required image count.

Project the admitted prefix to the ordinary record sequence for
legacy grammar admission. Skip witness entries. Give each copied
record its rank within the projected sequence, without mutating
the prefix or its images. Call the legacy prepare routine to admit
the transaction and detach its proposed images. Preserve its error.

Restore each proposed record's physical rank. The Begin follows
the full physical prefix. The other ordinary records follow in
their prepared order. The witness follows the new Commit, references
its rank and names the same transaction. Compute physical ranks
with unsigned counts so they are independent of host integer width. Check witness frame
admission before returning the plan. Return the zero plan on refusal.
The caller owns the result. Preparation performs no device effects.

Compare exact records and frame bytes for an empty legacy log,
a legacy-only prefix and a mixed prefix with one or more witnesses.
Cross vacancy count, duplicate transaction, inactive image, malformed
layout, a nonportable transaction ID, image width, no-image commit, detached ownership
and a mixed prefix that fits only if a witness is miscounted.
Run both lists, race, vet, tidy, 386, guided inputs and clean controls
for counting only ordinary records or placing the witness at the
wrong physical rank.

## Local verification

Commit `a8cc7395a14` matched 12,400 independent physical rank,
capacity and transaction decisions, including 1,335 admitted
plans. The held-out checks confirmed exact image ownership and
the original lower layout, rank and transaction errors. Both
lists reached 96.6% statement coverage. Race, vet, tidy, Linux/386,
Windows/amd64 compilation, 100,000 guided inputs and both exact
controls passed. Discovery added 16 expected dependency edges.
