# DB12d6c5a — Select from two WAL frontier banks

The three-copy experiment can lose availability during an ordinary
power cut. Begin with copies at rank 4, then publish rank 8 to the
first copy. A tear in the second can leave a valid rank 8, a torn
frame and a valid rank 4. Neither exact rank has quorum.

Arrange four disjoint copies into two banks. Banks contain slots 0 and
1, and slots 2 and 3. Replace both copies in one bank before starting
the other. At every cut in that order, one complete bank survives.
After both banks durably hold the new frontier, one damaged copy
cannot cause selection of an older rank.
[Prior experiment](DB12d6c5-go-wal-frontier-publication.md) · [Frame codec](DB12d6c1-go-wal-frontier-record.md)

Add the pure Go package `storage-wal-frontier-bank-selection`.

```go
type Selection struct {
    Record   storagewalfrontierrecord.Record
    Bank     int
    Matching [4]bool
}

func Select(epoch uint64, frames [4][]byte) (Selection, error)
```

Validate the requested epoch in the portable nonzero range and return
`ErrEpoch) on refusal. Decode the four frames in input order. Return
`ErrEpochMismatch` for a valid frame in another epoch. Vacant and
malformed frames supply no vote. A bank agrees when both of its
valid records match in all fields. Return `ErrNoBank` if neither agrees.

When both banks agree internally, select the later generation or bank
0 when all fields are equal. For any valid record that differs from
the proposed selection, require the adjacent earlier or later
generation and strictly ordered commit rank. Return `ErrConflict` for
an equal-generation disagreement, generation gap or rank reversal.
Return the selected bank, record, and a positional mask of all copies
matching the record. Preserve input bytes and return the zero selection
with every error.

The writer admits the complete WAL transaction before updating a bank.
A read-only selection authorizes later validation of that boundary.
Before redo or suffix clearing, reconcile both banks to the checked
selection. A subsequent writer begins after both banks agree.
A simultaneous torn update and independent media corruption may cause
a typed refusal. An ordinary single publication cut retains a bank.

Enumerate complete and torn ordered writes for each bank order. Cross
single-copy replacements, epoch and generation ceilings, bank ties
and conflicts, adjacent rank ordering and no-bank arrangements. Verify
that every ordinary cut retains a bank and that every admitted
post-publication result preserves the acknowledged rank after one copy
fault. Run both lists, race, vet, tidy, 386, guided inputs and named
controls for accepting votes across banks or selecting the older bank.
