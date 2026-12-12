# DB05e4c7 — Select the mounted NAND checkpoint bank

Both banks can hold valid authorities after publishing a new snapshot
and before erasing the old bank. Select the larger generation only
after validating both physical candidates.
[One bank reader](DB05e4c6-go-ftl-read-checkpoint-bank.md) · [Replay cursor](DB05e4b1-go-restore-ftl-metadata-watermark.md)

Add Go `ftl-checkpoint-bank-selection`.

```go
func Select(layout layout.Layout, read bankreader.ReadPage) (bankreader.Candidate, error)
```

Read bank A, then bank B, through the same callback and one stable
media view. Preserve an error from either read exactly. An absent
candidate means its first fragment or authority is erased or spent.
A read or committed-frame refusal comes back as an error, because
falling back could discard a newer published snapshot.

Return a named no-authority error when both banks are absent. Return
the only present candidate when exactly one is present. For two
present candidates, first require the same logical and physical
geometry. Equal generations are ambiguous. Otherwise compare their
full uint64 generations and require the newer candidate's mixed
sequence to be at least the older candidate's sequence. Give each
refusal a separate named error and return the zero Candidate on
every refusal. The selected result retains its detached snapshot.

A later publisher advances bank generation and places the next
suffix. This selection may observe a checkpoint at the same mixed
sequence as its predecessor. It produces no device writes and does
not replay suffix records.

Enumerate both banks' erased, spent, committed and invalid outcomes
using actual NAND transition results. Cross generation extrema,
equal generations, both rank directions, distinct geometry and hard
read refusals at each bank position. Check the actual read trace and
matching selected checkpoint. Run both build lists, race, vet, tidy,
386, guided inputs and clean controls for selecting the older
generation and ignoring a bank read error.
