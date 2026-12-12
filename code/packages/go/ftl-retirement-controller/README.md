# ftl-retirement-controller (Go)

This package connects a draining block in `ftl-allocation-retirement` to NAND
relocation and owner-loss transitions. Each call takes immutable device
and ledger values, checks that their block geometry agrees, gets the current
copy plan, and executes only its first move. The device replans on the next
call, so a spent destination from a prefix cut cannot be reused.

```go
nextDevice, result, err := ftlretirementcontroller.CopyNext(
    device,
    ledger,
    block,
    ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete},
)
if err != nil {
    // nextDevice is the original value and result is zero.
    return err
}
fmt.Println(result.Move.SourcePhysical, result.Move.DestinationPhysical)
fmt.Println(result.Receipt.Published, result.Receipt.Acknowledged)
```

Ledger geometry is checked before looking up the target: both erase-block
width and block count must match the device profile. Only a `Draining` ledger
block may be copied. Factory-bad, available, and retired blocks have typed
refusals. The exact ledger block fence is passed to the device planner. Empty
plans, active or incomplete device sources, insufficient capacity, and invalid
copy cuts are refused without changing either input value. A successful prefix
cut spends the planned destination while leaving the existing mapping readable.
Media completion publishes the copy even if acknowledgement was lost.

`CopyNextExcluding` uses the same transition with an optional caller-owned
destination mask. Empty masks add no restriction. A nonempty mask must have
one bit per physical erase block or returns
`ftlevacuationplan.ErrInvalidBlockMask` after the existing geometry and target
status checks. True bits are ORed into the detached ledger mask. The source
may itself be true because the block remains readable while it is copied.
Active evacuation and incomplete device blocks continue to fence destinations.

```go
nextDevice, result, err := ftlretirementcontroller.CopyNextExcluding(
    device, ledger, block, cut, []bool{false, true, false},
)
```

`Complete` observes the current device page map before completing a draining
block in the allocation ledger. It checks the same paired geometry and status
order as `CopyNext`, then requires zero live pages. Available and factory-bad
blocks retain their typed refusals, and a retired block can be completed again
only while empty. This operation changes the ledger value only. A later
physical erase remains a separate device transition, and the retired ledger
continues to fence the erased extent from allocation.

`ApplyFencedLoss` accepts a prepared in-service loss claim only while its
physical block remains `Draining`. It returns the lost owner's coordinates and
the block's completed-erase count without changing the ledger or scheduling an
erase. A failed claim or lifecycle check returns the original device and a
zero record.

The runtime depends on local ledger, relocation, read-fault claim, and
in-service fault-profile modules. Tests use an independent byte-array and
ownership model. They cover cut outcomes,
all-ones spent prefixes and retries, multiple retiring neighbors, geometry and
status refusal order, empty sources, destination shortages, an active source,
an incomplete source, and the 65,536-byte page boundary.

`ApplyFencedLoss` validates the supplied geometry pair and exact loss claim,
then permits the mapping loss only while the claim's physical block remains
`Draining`. It returns a `LossRecord` with the pre-transition erase count and
leaves the immutable ledger fence in place. It never schedules an erase.
Tests compare complete device and ledger state against an independent model,
including equal-byte sibling claims, replacement-staled claims, active
evacuation progress, a completed erase before loss, multiple owners, and a
subsequent allocation that still excludes the draining block.

## Verification

Run from this directory with Go 1.26.1 and `GOTOOLCHAIN=local`:

```sh
sh BUILD
go test -run=^$ -fuzz=FuzzCopyNextHistory -fuzztime=110000x
go test -run=^$ -fuzz=FuzzCopyNextExcludingHistory -fuzztime=30000x
go test -run=^$ -fuzz=FuzzCompleteRetirementHistory -fuzztime=110000x
go test -run=^$ -fuzz=FuzzApplyFencedLossHistories -fuzztime=25000x
GO=/path/to/go TMPDIR=/dev/shm python3 tools/check_mutations.py
GOARCH=386 go test -exec=/path/to/qemu-i386 ./...
GOOS=windows GOARCH=amd64 go test -c -o /tmp/ftl-retirement-controller.test.exe
```

The native tests compare every returned receipt, complete page bytes and
markers, logical reads, map state, block metadata, the predecessor device and
the ledger. Fixed-seed histories and fuzz targets execute independent
ownership models after copy, completion, and fenced-loss attempts. They cover occupied and
empty completion, multiple draining blocks, idempotent completion, and a
physical erase that leaves the allocation fence in place. The mutation runner
requires a passing clean control and kills seventeen isolated faults across
the copy, completion, and loss operations. The copy controls cover external
mask application and ownership, ledger-mask union, width validation, and cut
forwarding. The loss controls include lifecycle status, factory-bad
classification, erase-count reporting, and claim application.

On Go 1.26.1/Linux/amd64, `BUILD` and `BUILD_windows` both passed with 94.3%
statement coverage, including race and vet. Fixed seeds checked 5,120 copy
transitions and 2,048 completion attempts. Both `FuzzCopyNextHistory` and
`FuzzCompleteRetirementHistory` completed 110,000 inputs. The clean-controlled
mutation runner killed all seventeen named faults across the three operations. The
package test binary passed under Linux/386 QEMU and cross-compiled for
Windows/amd64. Native Windows execution was not performed.

`CopyNextExcluding` adds 20 bounded two-block mask/cut cases and eight
three-block combinations that verify the ledger fence remains present. A
separate 512-history seed ran 6,144 copy attempts against the owner model. The
new fixed fuzz campaign completed 30,000 history inputs, and all five new
clean-controlled mutations failed at their intended witnesses. The complete
package build retained 94.3% statement coverage with race and vet enabled.

The fenced-loss tests add 24 bounded four-command histories (96 command steps),
128 fixed-seed histories of 48 commands each (6,144 command steps, including
167 accepted losses), and a 25,000-input fixed fuzz campaign. They cover
geometry and claim precedence, available/factory-bad/retired/draining
statuses, stale and replaced claims, equal-byte sibling claims, active
evacuation progress, an after-media erase with a lost acknowledgement before
a nonzero block/count record, and continued allocation exclusion. Both Linux
command lists passed with 94.3%
package statement coverage, including race and vet. Linux/386 execution under
QEMU and Windows/amd64 test-binary cross-compilation passed. Native Windows
execution was not performed.
