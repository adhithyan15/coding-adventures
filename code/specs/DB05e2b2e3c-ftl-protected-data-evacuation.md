# DB05e2b2e3c — Protect a data evacuation through finish

Apply the current metadata reservation and retirement ledger at
every command of one data evacuation. The public entry points
belong to `ftl-metadata-device`. The caller supplies the current
layout and ledger at each call.
[Data victim policy](DB05e2b2e2b2-ftl-data-victim-policy.md) · [Direct data erase](DB05e2b2e1-ftl-protected-data-erase.md)

```go
func BeginDataEvacuation(device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger,
    block int64) (ftlnandrelocation.Device, error)

func CopyNextDataEvacuationPage(device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger,
    cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.EvacuationCopyReceipt, error)

func FinishDataEvacuation(device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger,
    cut ftlnandrelocation.EraseCut,
) (ftlnandrelocation.Device, ftlnandrelocation.EraseReceipt, error)
```

Compose layout and ledger fences, then check current device
geometry using the same order and typed errors as data writes and
erases. At begin, validate the signed block index. Copy and finish
use the active block reported by the device and return the existing
no-active refusal when no evacuation is active.

Before delegating any command, refuse a target whose
`DataExcluded` bit is set with `ErrDataReclamationBlockExcluded`.
This includes metadata, factory-bad, draining and retired blocks.
The target fence precedes checks of remaining owners, spare capacity,
erase budget, quarantine progress and the media cut. A refused
command preserves the original device, including an active or
incomplete target, and returns an empty receipt where applicable.

Pass the composed destination fence to raw begin and copy. Begin
applies the existing stale-page and erase constraints. Copy plans
against the latest capacity before selecting the next destination.
The raw device continues to fence all incomplete blocks and to
interpret accepted program cuts. Finish delegates to the existing
erase transition after the active target passes the current policy.
Full media completion releases its active fence even if the caller
loses the acknowledgement.
[Raw begin](DB05e2b2e3a-ftl-evacuation-start-fence.md) · [Raw copy](DB05e2b2e3b-ftl-active-copy-fence.md) · [Raw finish](DB05c3b2-ftl-evacuation-coordination.md)

Use a matching selection and begin under one immutable policy.
Exercise all program and erase cuts in the six-page case with
metadata pages two and three and the sole allowed initial copy
destination at page five. A partial copy spends page five, so a
retry needs newly allowed capacity. Cover changed source policy,
changed destination policy, reduced full-plan capacity and resume
after eligibility is restored. Check factory, draining, retired
and reserved masks separately, incomplete destination quarantine,
lost erase acknowledgement, partially erased active state and
all retained inputs and receipts. Compare both raw transitions
under explicit allowed masks and an independent public model.
Run both package command lists, fixed guided fuzz, clean-controlled
mutants, race, vet, architecture checks and the emitted recipe.

## Local evidence

The reviewed implementation is `77257050b51` with runtime
SHA-256
`46a4a8901aab0d2dad7a64f56d887a18a0a5777c84e30c5b975b80fdb48db754`.
The independent public policy model matched 1,068,627 commands,
including 27,709 successful transitions and 254,962
excluded-target refusals. It compared the composed masks and
refusal decisions with admitted raw operations across geometries
through six pages. Separate histories exercised every cut,
factory-bad, draining and retired states, changed layouts and
ledgers, retained media and resumed incomplete erase.

Both Linux command lists passed with race and vet. Package
statement coverage was 96.7%, and each of the three new entry
points reached 100%. Two guided campaigns ran 100,000 inputs
each. The clean control passed and the suite caught all 26
named mutations, including four for the protected lifecycle.
Linux/386 ran under QEMU and Windows/amd64 compiled.

The emitted recipe passed from a clean path with spaces. All
5,981 graph records and 5,980 Linux recipes matched the prior
export. Native Windows execution and formal proof remain pending.
