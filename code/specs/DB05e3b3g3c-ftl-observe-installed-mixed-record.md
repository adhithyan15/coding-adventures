# DB05e3b3g3c — Observe a mixed record in the installed metadata region

Read one physical slot from the device's current metadata reservation.
Reuse the [installed reservation guard](DB05e2b2b2c2-ftl-protected-metadata-slot.md)
and the [mixed record reader](DB05e3b3g3b-ftl-protected-mixed-record-reader.md).
The controller uses the returned evidence to establish durable
erase-intent authority.

Add the following operation to Go `ftl-metadata-device`.

```go
func ObserveMetadataRecord(
    device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    profile nandinservicereadfaults.Profile,
    block, page int64,
) (ftlmetadatarecordreader.Observation, error)
```

Apply the installed slot guard first. Observe the selected block from
the same device value, then pass it to the mixed slot reader with
the supplied profile and metadata coordinates. The mixed reader
checks readability, physical erase progress and the frame envelope.
Preserve the first error and return a zero observation on refusal.
Successful reads preserve the metadata block's physical generation
and any separate target generation in the decoded record. The caller
receives a detached stale mask and may retain an older read.

Compare against the existing protected read behavior for erased, spent
and committed mapping slots. Replay both record families and a
committed malformed slot on one actual device. Cross geometry and
reservation errors, owners in another reserved block, unreadable and
incomplete media, and valid physical reads with invalid frames.
Exercise unrelated slots and compare complete device snapshots.
Verify array ownership, all 56 program cuts, exact error precedence,
both command lists, race, vet, guided inputs and mutation controls
for skipping qualification and losing the metadata generation.

## Local verification

The implementation is in `dc594b40242`. An independent Go model
matched 10,080 installed-slot observations and 120 detached erase masks
across mapping and erase-intent program cuts. It also matched 11
combined reservation, physical and frame error cases. The model passed
with the race detector.

The emitted Linux recipe passed with 96.3% statement coverage, race
and vet. The Windows command list ran on Linux, the Linux/386 test
binary ran under QEMU, and the Windows/amd64 test binary compiled.
The guided campaign completed 100,000 executions. All 30 mutation
controls detected their expected differences, including skipped
qualification and substitution of the target for the physical generation.
`go mod tidy -diff` passed, and all 6,002 build graph rows and 6,001
emitted Linux recipes matched the previous snapshot byte for byte.
