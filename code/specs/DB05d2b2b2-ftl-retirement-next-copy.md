# DB05d2b2b2 — Execute the next readable NAND retirement copy

Compose the verified retirement ledger, read-only device plan and
native NAND page-copy transition. The downstream Go package is
`ftl-retirement-controller` and its operation takes both immutable
values:

```go
func CopyNext(
    device ftlnandrelocation.Device,
    ledger ftlallocationretirement.Ledger,
    block int64,
    cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.EvacuationCopyReceipt, error)
```

Read the ledger's `BlockFence` first. Propagate its unconfigured
refusal. Compare the returned pages per block and block count with
the device reclamation snapshot before accessing any target.
Use the controller's `ErrGeometryMismatch` when the snapshot
has no block geometry or either component differs. Equal total page
counts alone are insufficient.

Check the ledger block address through `Status`. Permit only
`Draining`. Refuse a factory-bad target with `ErrFactoryBad`.
Refuse available and retired targets with `ErrNotDraining`. Use
`PlanRetirementDrain` with the exact ledger fence, preserving
its source and capacity refusals. Use `ErrEvacuationNoLivePages`
if the native plan is empty.

Use the first current move in the plan and `CopyLivePage` for
the transition, including cut validation and revalidation of both
locations. Propagate a copy refusal with the original device and
zero receipt. An admitted cut returns the move and physical media
receipt. Before-pulse leaves the destination free. A prefix attempt
consumes its destination and keeps the old live bytes. A ready page
publishes its new mapping, even if acknowledgement was lost. A retry
plans again from the supplied current device. Keep the ledger and all
previous device values immutable. Erase, begin and complete
retirement are separate controller operations.

Use an independent step model for source status, availability,
physical ordering, bytes, marks, map, receipts and cut outcomes.
Include geometries with equal physical page counts and different
block sizes, every target disposition, zero remaining erase budget,
multiple retiring blocks, empty source, fenced capacity, active and
incomplete device blocks, spent all-255 prefixes, and earlier device
values. Check fault precedence, fresh plans and exact full states
through exhaustive and fixed-seed histories, fuzz and targeted
mutation controls. Keep the dependency graph downstream of both
ledger and relocation.

## Validation

The independent model matched 67,314 commands across 4,898 cases,
including 32,906 native next-copy calls and 19,310 host writes. It
checked both current and earlier device values, ledger status, map,
page bytes, markers, erase state, logical read and exact receipts
after each command. It covered the five admitted cut observations,
then rechecked which physical page owned every readable value.

Both normal command lists ran on Linux with 100% statement
coverage. Race and vet passed, Linux/386 executed under QEMU,
and Windows/amd64 tests compiled. The package ran 110,000
history fuzz inputs and five clean-controlled mutation witnesses.
The coordinator replayed another 30,000 history fuzz inputs.
Native Windows execution is pending.
