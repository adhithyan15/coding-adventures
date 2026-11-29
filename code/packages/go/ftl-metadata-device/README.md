# ftl-metadata-device (Go)

`ftl-metadata-device` uses a fixed metadata layout and an allocation-retirement
ledger to fence host writes and retirement copies on a relocation device. Both
operations check the pure layout/ledger composition first and verify the
erase-block geometry.

`EraseDataBlock` applies that same current composition before permitting a
data-block erase. Metadata-reserved, factory-bad, draining, and retired blocks
return `ErrDataReclamationBlockExcluded` before the lower device examines
occupancy, erase budget, progress, or cut. For an admitted block, the wrapper
returns the exact `EraseBlock` result, including partial progress, retries,
lost acknowledgements, and lower-layer refusals. The raw device erase remains
available to a later metadata-compaction protocol.

`StartDataEraseWithIntent` first applies the same policy, then captures the
current pre-erase roles, selects the unique admitted intent for that target
generation, rereads its metadata slot, and compares both the installed frame
and current capture. Only after these checks does it issue the requested raw
erase cut on the checked device value.

`ReadAppendOnlyMetadataWindow` reads reserved metadata slots in ascending
physical order and admits the committed mixed-record prefix through the replay
cursor. Spent pages consume positions without moving the cursor. It retains the
first erased address for append, treats an exact duplicate as consumed without
adding another accepted observation, and refuses a later spent or committed
slot after the first erased position.

`ReadAppendOnlyMetadataWindow` scans every reserved metadata slot in physical
order. It skips spent positions, replays committed records through the mixed
sequence cursor, returns the first erased address for append, and refuses a
committed or spent slot after that gap. Exact duplicate records consume their
slot without adding a second accepted observation.

`ReadCapturedMetadataWindow` applies the same append scan to a detached raw
media capture before page-map restoration. It validates the layout/capture
dimensions and read-profile geometry, then reads each reserved position from
the supplied block image. Both entry points share one ordered append scanner,
so read faults and the first sequence or suffix refusal have the same
precedence.

`PublishDataEraseIntent` selects and revalidates the one installed intent for
the target generation. If none exists, it captures current roles and programs
the next sequence at the scanned append address. A committed after-media or
complete write is durable even if the caller lost its acknowledgment; retries
reuse the installed record without issuing a second program.

`SelectDataVictim` ranks current stale-bearing data blocks using the metadata
and retirement exclusions, incomplete-erase quarantine, and erase budget.
Incomplete blocks are excluded as both victims and copy destinations. Blocks
with no remaining erase budget are excluded only as victims, so their free
pages may still provide copy capacity. The result is read-only; callers must
carry the same policy into the subsequent plan and copy lifecycle.

```go
next, receipt, err := ftlmetadatadevice.WriteData(
	device, layout, ledger, logicalPage, payload,
	ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete},
)
if err != nil {
	return err
}
fmt.Println(receipt.Physical, receipt.Published, receipt.Acknowledged)
```

`CopyNextData` asks the retirement controller to make its next planned copy
while passing the metadata-only block mask. The controller adds its ledger
protection and the device adds active-evacuation and incomplete-erase fences.

```go
next, result, err := ftlmetadatadevice.CopyNextData(
	device, layout, ledger, drainingBlock,
	ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete},
)
if err != nil {
	return err
}
fmt.Println(result.Move.Logical, result.Move.DestinationPhysical)
```

Both wrappers return the original device and a zero receipt on refusal. A
successful prefix spends only the selected eligible page. A media-complete
operation publishes before acknowledgement, and all outcomes preserve bytes
and program markers in every metadata block.

`ObserveMetadataSlot` combines the same layout/ledger/device geometry gate
with a configured in-service read-fault profile. It requires the selected block
to be reserved, rejects the first reserved block that still has a live data
owner, and passes a detached physical block observation to the slot reader.
Fault profile bounds and readability are checked by that reader. The wrapper
returns its exact erased, spent or committed observation, or a zero observation
on refusal. It does not install a layout or change device state.

```go
slot, err := ftlmetadatadevice.ObserveMetadataSlot(
	device, layout, ledger, faults, metadataBlock, pageInBlock,
)
if err != nil {
	return err
}
fmt.Println(slot.State, slot.Record.Sequence, slot.CompletedErases)
```

`ProgramMetadataSlot` uses the same layout, ledger, device/profile geometry,
coordinate, reservation, and reserved-owner checks. It then checks the selected
slot's current readability before encoding the record with `EncodeSlot`, and
forwards the full payload and requested cut to `ProgramUnownedPage`. The returned
receipt reports the absolute physical page and exact program/acknowledgement
state. Refusals preserve the input device and return a zero receipt. A full
frame-length prefix is still `Spent`: the record frame and checksum are present,
but its final commit marker remains erased.

`ProgramEraseIntentSlot` is the FTLE sibling writer. It follows the same
ordered protection and readability path, encodes the retained erase identity
as a fixed 52-byte frame plus its terminal marker, and delegates the requested
cut to the unowned-page transition. The mixed record reader observes every
prefix state: a full 52-byte frame with an erased marker remains spent, while
an `AfterMedia` write is committed even without acknowledgement. The intent's
recorded erase generation remains distinct from the physical generation in the
block observation.

`ProgramCheckpointSlot` accepts one already-encoded 53-byte checkpoint
fragment or authority. After the shared reservation/owner guard and selected
page read check, it requires the terminal marker to classify as committed;
invalid markers retain their page-codec error and a spent payload returns
`ErrCheckpointPayloadSpent`. The exact payload and cut are forwarded to the
unowned-page program transition.

`ObserveMetadataRecord` applies the same installed-slot guard as the mapping
observer, captures the selected block from the supplied immutable device, and
uses the mixed record reader. A committed FTLM page returns the same mapping
record as `ObserveMetadataSlot`; a committed FTLE page returns its detached
erase-intent mask. The result keeps physical block coordinates and completed
erase generation separate from any target generation stored in the record.
Refusals return a zero observation without changing the device.

Tests compare writes with an independent lowest-eligible-page model and the
admitted lower write result. Copy tests cover all program cuts, three metadata
placements, a metadata block that is the lowest free destination, re-planning
after a spent prefix, a published unacknowledged copy, and full-state parity
with the controller given an explicit metadata mask. They also verify
factory-bad/retired/active/incomplete exclusions, geometry precedence,
capacity exhaustion, and unchanged metadata bytes and markers. Slot tests
cover erased/spent/committed pages, owner-conflict ordering, unavailable
profiles, incomplete erases and the later completed generation.

`PrepareCapturedRecovery` composes the captured metadata window, original-rank
mapping projection, terminal owner qualification, and interrupted erase binding
before restoring a detached page-map snapshot. It rejects surviving unreadable
owners with `ErrUnsettledOwner` and their logical address. The returned window
retains accepted mixed observations and the append point.

The H3d2b2 tests construct real device histories with mapping ranks 1 and 3
around an erase-intent rank, replacement and durable loss, physical reuse, an
incomplete erase, and a completed erase whose acknowledgement was lost. They
check reserved metadata marker roles, input preservation, detached maps and
intent masks, unreadable-owner refusal and later loss. A 96-case seeded model
varies cut prefix, completion, loss and read availability; the guided recovery
target is bounded to 16 input bytes and passed 100,000 executions. Two new
clean-controlled mutations check marker-derived interrupted roles and loss of
the projected logical-to-physical map.

`ReopenCaptured` installs the prepared settled map into the matching raw
capture, then composes the current metadata reservation and retirement ledger.
It also requires every unavailable non-metadata block to be ledger-excluded.
`RecoveredDevice` retains those fences, forwards detached media and logical
reads, and permits `ResumeErase` only for a currently incomplete data block.
Refusals preserve the recovered value and return a zero receipt; completion
with a lost acknowledgement still clears the interrupted state.

The H3d2b3 tests reopen two nonadjacent interrupted targets and resume them
independently, including shorter-prefix and lost-ack completion. They compare
reopened reads and media with the lower settled restore and raw retry, retain
predecessor values, and check reservation, retirement, completed-target, and
unfenced-unavailable refusal order. A deterministic 128-case model and the
`FuzzReopenCapturedRecoveryHistories` target exercise reopen and resume; the
guided target passed 100,000 executions. Two clean-controlled mutations check
the current data-erase fence and rejection of a completed erase generation.

## Verification

With Go 1.26.1 and `GOTOOLCHAIN=local`, run `sh BUILD`, then:

```sh
go test -run=^$ -fuzz=FuzzWriteData -fuzztime=30000x -parallel=2
go test -run=^$ -fuzz=FuzzCopyNextDataHistory -fuzztime=30000x -parallel=2
go test -run=^$ -fuzz=FuzzObserveMetadataSlotHistory -fuzztime=30000x -parallel=2
go test -run=^$ -fuzz=FuzzObserveMetadataRecord -fuzztime=100000x -parallel=1
go test -run=^$ -fuzz=FuzzProgramMetadataSlot -fuzztime=30000x -parallel=2
go test -run=^$ -fuzz=FuzzProgramEraseIntentSlot -fuzztime=100000x -parallel=1
go test -run=^$ -fuzz=FuzzSelectDataVictimHistories -fuzztime=30000x -parallel=2
go test -run=^$ -fuzz=FuzzPrepareCapturedRecoveryHistories -fuzztime=100000x -parallel=1
go test -run=^$ -fuzz=FuzzReopenCapturedRecoveryHistories -fuzztime=100000x -parallel=1
go test -run=^$ -fuzz=FuzzDurableWriteCutPairs -fuzztime=100000x -parallel=1
GOARCH=386 go test -exec=/path/to/qemu-i386 ./...
GOOS=windows GOARCH=amd64 go test -c -o /tmp/ftl-metadata-device.test.exe
GO=/path/to/go python3 tools/check_mutations.py
```

Native Windows execution is not claimed.

The data-erase wrapper was compared with the raw erase for all five cut shapes
in three bounded initial states (15 transition comparisons), then exercised
for 1,024 fixed-seed command steps and 30,000 coverage-guided inputs. Tests
prove a raw erase can reclaim a committed metadata page while the guarded path
refuses it, and verify metadata, factory-bad, draining, and retired fences.

The protected-slot adapter adds a 512-history model/lower-reader cross-check,
signed address and profile-stage refusals, first-owner precedence across two
reserved blocks, and raw observation through incomplete and media-complete
erase generations. The program model checks 112 prefix/cut transitions for
publication and loss records, including the checksum-valid spent prefix, plus
readability/codec/cut precedence, retries and 2,048 seeded commands (42
accepted, 2,006 refused). The FTLE writer checks all 56 physical cuts through
the mixed record reader, six precedence layers, independent page-model parity,
and 5,000 seeded histories; its guided program target is bounded to 100,000
inputs. Mixed-record observation checks both record families across all 56
write cuts, mapping-reader parity, incomplete and malformed media precedence,
detached masks, and separate physical/target generations. Linux/amd64 Go 1.26.1
passed `sh BUILD` with 95.7% statement coverage, race and vet. The metadata
observer and program fuzz targets each passed 30,000 executions. The mixed
record observer passed 100,000 guided inputs. Thirty clean-controlled
mutations check protected reads, record
validation, cut forwarding, exact payloads, and existing metadata fences.
Linux/386 runs under QEMU and Windows/amd64 cross-compiles.

The data-victim selector compares metadata/ledger exclusions, incomplete
quarantine, and victim-only erase-budget readiness before delegating ranking to
the split-mask selector. Its independent evaluator checks seeded mixed write
and erase histories, and every chosen victim is cross-checked with a fenced
retirement plan for the same immutable device. Tests include maximum geometry,
active refusal precedence, and an exhausted block that supplies free copy
capacity. The retained 2-second history campaign passed 10,746 executions;
four clean-controlled mutations cover active refusal, incomplete capacity,
exhausted-victim filtering, and composed metadata/ledger fences.

`BeginDataEvacuation`, `CopyNextDataEvacuationPage`, and
`FinishDataEvacuation` recompose the current metadata and retirement policy at
each step. A protected active target refuses before capacity, owner, erase
budget, quarantine, or cut checks. Copy planning receives the current
destination mask, so a spent prefix can resume after policy changes while
incomplete erase blocks remain quarantined. A completed erase releases its
active fence even when its acknowledgement is lost. Tests compare each wrapper
with the corresponding raw transition under the same explicit fences, exercise
all copy and erase cuts, and run 96 seeded eight-step histories. The fuzz target
bounds command streams to 128 bytes; four clean-controlled mutations check the
begin, copy-mask, copy-target, and finish-target protections.

The protected evacuation tests passed under Go 1.26.1 on Linux/amd64. The
package build passed with 93.5% statement coverage, race detection and vet. The
two-second protected-history fuzz run completed 26,614 executions. Linux/386
tests passed under QEMU, and Windows/amd64 compiled; native Windows execution
was not run. The package mutation runner passed its clean control and all 48
named mutations, including the four protected-evacuation controls and two
settled-recovery controls.

`RecoveredDevice.Write` first validates whether the mapping cut is reachable,
then reserves the first erased metadata slot before programming data. An
unacknowledged data cut returns a reopened value with no mapping sequence. An
acknowledged data program publishes an FTLM record carrying the actual media
erase generation and the prior durable publication rank, then reopens the
exact resulting image. The receipt separates data-page consumption, metadata
durability, and host acknowledgement.

Durable-write tests cover every mapping cut, the checksummed frame prefix with
its erased commit marker, data cuts that keep the prior owner, equal-byte
replacement, mixed mapping/erase-intent ranks, a prior durable loss, full-window
and cut-pair refusals, and predecessor/payload ownership. The 100,000-input
`FuzzDurableWriteCutPairs` campaign passed. Two additional clean-controlled
mutations ensure an uncommitted cut cannot publish early and the mapping record
uses the correct prior rank. The package mutation runner now passes its clean
control and all 48 named controls.
