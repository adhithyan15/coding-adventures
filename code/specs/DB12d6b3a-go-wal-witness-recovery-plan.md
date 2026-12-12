# DB12d6b3a — Admit a witnessed WAL recovery plan

Read the whole reservation before deciding whether its durable
records support redo. An adjacent witness can identify one
nonzero damaged Commit slot under the single damaged page model.
The recovery plan preserves the physical rank of every record.
[Witness design](DB12d6b-go-wal-commit-witness.md) · [Strict mixed scan](DB12d6b2b2-go-wal-witness-scan.md) · [Redo planning](DB12c1-go-wal-redo-plan.md)

Add `storage-wal-witness-recovery-plan` in Go.

```go
type Plan struct {
    Records       []storagewalrecord.Record
    LastLSN       uint64
    Reconstructed storagewalrecord.Record
}

func Admit(data storagepagelayout.Layout, pages [][]byte) (Plan, error)
```

The caller supplies one stable capture of the entire reserved WAL.
Returns contain owned record images. LastLSN is the rank of the last
admitted physical entry, including a trailing witness if present.
Reconstructed is the zero record on an ordinary replay plan.
Every refusal returns the zero plan.

Run the existing strict mixed scan first. With an admitted vacant
suffix or full reservation, take its ordinary records in physical
order and validate the entire redo grammar and page images with the
existing redo planner. Keep the ordinary ranks and admit valid
ordinary Commit records with or without a witness. An isolated
malformed tail returns the existing `DamagedTailError` with its
exact page and cause. Preserve other strict scanner errors.

An exact occupied-after-tail error permits a synthesis check. The
first tail must be a nonzero page rejected by the slot decoder. Its
immediate successor must decode to a witness with its own exact
physical rank, the damaged rank, and the only active transaction
ID before the damaged page. The preceding ordinary entries must
admit their transaction state. Substitute one canonical Commit
page in a detached slice of page references and require the strict
scanner to admit the whole substituted reservation. Require the
redo planner to admit every ordinary record before returning the
result, including later records. Retain the original strict error
if the substitution or its grammar fails. Preserve every captured
page and its bytes.

Keep this check separate from append admission. The append path
requires a clean physical suffix. The recovery plan authorizes
redo only. No transaction is inferred from an all-zero predecessor,
a CRC-valid replacement, an absent or damaged witness, or a
second malformed page. The following device layer owns writes.

Compare with an independent framing and transaction oracle that
covers clean legacy and mixed streams, exact physical ranks, the
one active transaction gate, position and transaction mismatch,
second damage, every vacant predecessor, valid conflicting
records, and noncanonical widths. Include admitted commits with
later ordinary records and witness slots. Use native lists, race,
vet, tidy, 386, coverage-guided inputs and clean controls for
vacancy synthesis and skipping suffix preflight.
