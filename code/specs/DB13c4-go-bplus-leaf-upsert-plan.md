# DB13c4 — Plan a leaf edit and split only when capacity requires it

Combine a single-key edit with the verified split calculation.
The caller can publish one page when the edited records fit or
publish both pages and the promoted separator after a split.
[Leaf upsert](DB13c1-go-bplus-leaf-upsert.md) · [Leaf split](DB13c2-go-bplus-leaf-split.md)

Extend the Go package `storage-bplus-leaf-upsert`.

```go
func PlanUpsert(page, key, value []byte, rightPage int64) (storagebplusleafsplit.Result, error)
```

Decode the leaf and make the same ordered logical edit used
by Upsert. Share that logic and retain Upsert's public contract.
Try encoding the edited leaf at its original width. A successful
encoding returns its bytes in Left with nil Right and Separator.
The unused right page parameter has no effect in that case.

On the leaf codec's page-full error, pass the exact edited
records, original link, width and requested right page into
Split. Preserve its result. Preserve every other encoding or
decoding error directly. All refusals return a zero result.
Successful images and separators own their bytes. Inputs stay
caller-owned and unchanged.

Compare with independent map edits and exhaustive byte fits.
Check replacement that outgrows a page, insertion without a
split, ordered split links, promoted key and exact errors.
Verify that invalid unused right page IDs do not affect a
fitting edit. Run both build lists, coverage, race, vet,
guided inputs and clean mutation controls for splitting a
fitting edit and splitting the original unedited records.

## Local verification

The implementation is in `4690916d749`. A separately encoded
map model matched 6,900 exact edit and split decisions, including
2,423 successful splits. The previous 37,260 Upsert decisions
still passed. Both command lists passed at 95.8% statement
coverage with race, vet, tidy, two guided campaigns and four
clean mutation controls. Build discovery added only the split
dependency to the existing module.
