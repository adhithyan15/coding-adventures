# DB05e4c9a — Admit one physical slot into an FTL append prefix

The existing metadata-device scan and a checkpoint bank suffix use
the same erased, spent and committed page rules. Keep the rules in
one bounded transition. A scan supplies an empty cursor for a new
log or restores the exact cursor stored in its selected checkpoint.
[Physical slot decoder](DB05e3b3g2-ftl-mixed-metadata-record-slot.md) · [Checkpoint cursor](DB05e4b1-go-restore-ftl-metadata-watermark.md)

Add Go `ftl-metadata-append-prefix`.

```go
type Progress struct {
    Cursor     replay.Cursor
    SeenErased bool
}
type Outcome uint8
func Admit(before Progress, slot recordslot.Observation) (Progress, Outcome, error)
```

Name the five successful outcomes FirstErased, ErasedTail, Spent,
Accepted and Duplicate. A first erased slot sets SeenErased and
leaves the cursor unchanged. A later erased slot leaves the whole
state unchanged. A spent slot before the first erased slot leaves
the cursor unchanged. A spent or committed slot after the first
erased slot is a typed append-position refusal.

For a committed slot before the first erased slot, use the
existing replay cursor admission. Advance only on Accepted and
preserve the exact identity on Duplicate. Preserve the cursor errors
verbatim. A state outside the three known physical
slot states gets a named refusal. Every refusal returns the exact
prior state and zero outcome. The caller provides observations
from the physical decoder. It retains coordinates and any
associated observation after a successful transition.

Compare transcripts against an independent prefix model with
and without a restored mixed cursor. Use actual erase, partial
program and complete NAND states, mixed record families, exact
duplicate identities, conflicting ranks, holes and generation
limits. Cross the append-position refusal with cursor errors to
confirm precedence. Run both build lists, race, vet, tidy, 386,
guided inputs and clean controls for advancing on a spent page
and accepting a programmed slot after the first erased one.

The next adapter will preserve the existing whole-area scanner
and introduce physical suffix scans after a mounted snapshot.
