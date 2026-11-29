# DB05e3c2 — Publish one durable logical NAND write

Program the new page under the existing allocation fences, then
publish a metadata record that names it. Return ownership rebuilt
from the exact raw result of that operation. A data-page program
can survive a crash while its mapping still points to the old page.
[Boundary audit](DB05e3c1-ftl-host-publication-audit.md) · [Reopen](DB05e3b3h3d2b3-ftl-reopen-and-resume.md)

Extend Go `ftl-metadata-device` with a sequential transition on the
recovered value.

```go
type DurableWriteCut struct {
    Data    ftlnandrelocation.Cut
    Mapping ftlnandrelocation.Cut
}

type DurableWriteReceipt struct {
    DataPhysical   int64
    DataProgrammed bool
    Metadata       MetadataSlotAddress
    Sequence       uint64
    Durable        bool
    Acknowledged   bool
}

func (device RecoveredDevice) Write(
    logical int64,
    payload []byte,
    cut DurableWriteCut,
) (RecoveredDevice, DurableWriteReceipt, error)
```

Keep the input payload stable during the operation. Start with
cut-pair shape. A data cut other than `Complete` requires a zero
mapping cut, since a lost data acknowledgement ends the command.
Use `ErrUnreachableMappingCut` for a different mapping cut in
this case. Then read the installed mixed window under the same
layout, ledger and retained read profile. Require its first erased
append position with `ErrMetadataWindowFull`. Reserve that position
before the data operation.

Call the protected data write with the requested logical address,
payload and cut. Preserve its typed refusals and target selection.
Report its selected physical ordinal and whether the valid program
consumed a page. An unacknowledged data program has no metadata
receipt or sequence. Reopen its exact physical result under the
same fences. If a new data page was consumed, recovery retains it
as a stale orphan and keeps the preceding owner.

After acknowledged data, derive the actual target generation from
the resulting media. Find the old owner's durable publication rank
in the previously admitted window, using zero for no owner. Append
a `Publish` mapping record at the reserved position with the next
global sequence, using the existing protected program transition.
Reopen from the exact resulting capture. The new owner is visible
after a committed metadata marker, including a lost acknowledgement.
Only an acknowledged metadata program acknowledges the host write.
Record the attempted slot and sequence for every valid mapping cut.

All refusals return the original recovered value and a zero receipt.
The modeled transitions operate on value-owned state, so a refused
parameter or failed admission releases no speculative state to the
caller. Restore the read profile in the private recovered value so
reads and writes use the same admission conditions.

Test first publication and replacement across every data and metadata
cut, including prefix zero, equal bytes, and a checksummed prefix
with an erased commit byte. Exercise an original prior rank across
mixed records, prior loss, a used metadata suffix, full reservation,
reserved/retired blocks and interrupted targets. Verify detached
reads, repeated reopen, exact acknowledgements and crossed refusals.
Run both command lists, race, vet, guided inputs and clean controls
that publish before the mapping marker or use the wrong prior rank.

## Local verification

The implementation is in `55237a9a71d`. An independent caller checked
1,332 reachable data and mapping cut pairs across three actual erase
generations, old-owner replacement and prior durable loss. It matched
raw bytes, exact markers, outcomes, ranks, receipts and reopened
ownership. A separate trace wrote data after a protected erase
retry and verified that the interrupted block remained fenced.
The independent caller passed race and vet.

Both command lists passed at 93.5% statement coverage with race and
vet. Module tidy, 100,000 guided inputs and all 48 mutation controls
passed. All 6,014 graph rows and 6,013 Linux recipes remained
byte-identical.
