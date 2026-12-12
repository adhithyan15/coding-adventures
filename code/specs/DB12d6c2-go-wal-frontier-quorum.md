# DB12d6c2 — Select a WAL frontier from three frame copies

Two observations with the same bytes can require different decisions.
Start with two copies at rank 4. A cut after the first copy reaches
rank 6 leaves ranks 6 and 4. A fully acknowledged rank 6 followed by
replacement of the second copy with its old bytes leaves the same
pair. Both images contain valid frames. Choosing rank 4 in the second
history can discard acknowledged records. Choosing rank 6 in the first
history assumes authority that the two frames do not establish.

Use three disjoint copies. A writer reserves and persists the complete
transaction before advancing the first copy. It may acknowledge the
frontier and begin data writes after all three copies durably agree.
A quorum selects a recovery candidate. Reconcile all three copies to
the candidate before any redo or suffix clearing. A restart during
reconciliation starts by selecting the quorum again. A subsequent
publication begins from three matching copies. The model admits a
serialized writer, an interrupted publication, and one arbitrary
replacement confined to a single frontier copy. WAL validation has its
own fault contract.
[Record codec](DB12d6c1-go-wal-frontier-record.md) · [Publication and recovery design](DB12d6b-go-wal-commit-witness.md#separate-prioritized-design-db12d6c-safe-suffix-truncation)

Add the pure Go package `storage-wal-frontier-quorum`.

```go
type Selection struct {
    Record   storagewalfrontierrecord.Record
    Matching [3]bool
}

func Select(epoch uint64, frames [3][]byte) (Selection, error)
```

Validate the caller epoch in the portable nonzero range and return
`ErrEpoch` on refusal. Decode each frame with the admitted codec.
A valid frame for another epoch yields `ErrEpochMismatch`.
A malformed or vacant copy supplies no vote. At least two successfully
decoded records must agree on every field. Return `ErrNoQuorum` when
they do not. Preserve the three input positions in `Matching`.

If the remaining copy is valid and differs from the quorum record, it
must be the adjacent earlier or later generation and its commit rank
must follow that order. Return `ErrConflict` for a different rank in the
same generation, a generation gap, or a rank reversal. Return zero
`Selection` on every refusal. Preserve all input bytes. Selection has
no device effects.

Compare bounded histories with an independent selector and ordered
publication model. Include position permutations, interrupted advances,
one-slot erasure and replacement, wrong epochs, equal-generation
conflicts, and nonmonotone ranks. Verify normal cuts before, between
and after copy publications, including two durable newer copies before
caller acknowledgement. Demonstrate that rank cannot retreat below
a fully published frontier after one slot replacement and that a
quorum alone leaves data writes gated until reconciliation. Run both
lists, race, vet, tidy, 386, guided inputs and mutation controls for
allowing one vote or ignoring the commit rank.
