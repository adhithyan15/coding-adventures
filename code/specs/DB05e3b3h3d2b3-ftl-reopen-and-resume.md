# DB05e3b3h3d2b3 — Reopen a recovered NAND image and resume a protected erase

Install a settled page map with its matching raw physical capture.
Keep the reservation and retirement fences on every subsequent
erase retry. The settled map preserves the stale roles that an
interrupted erase has already cleared from physical markers.
[Prepared recovery](DB05e3b3h3d2b2-ftl-prepare-settled-map.md) · [Raw restore](DB05e3b3c-ftl-restore-interrupted-erases.md)

Extend Go `ftl-metadata-device` with an immutable recovered value.

```go
type RecoveredDevice struct { /* private device and fences */ }

func ReopenCaptured(
    media ftlnandrelocation.MediaObservation,
    layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    profile nandinservicereadfaults.Profile,
) (RecoveredDevice, error)

func (device RecoveredDevice) ObserveMedia() (ftlnandrelocation.MediaObservation, error)
func (device RecoveredDevice) Read(logical int64) ([]byte, bool, error)
func (device RecoveredDevice) ResumeErase(
    block int64,
    cut ftlnandrelocation.EraseCut,
) (RecoveredDevice, ftlnandrelocation.EraseReceipt, error)
```

Open by preparing the captured recovery and passing its settled map
with the same capture to `RestoreWithInterruptedErases`. Compose the
supplied retirement ledger with the metadata reservation and check
that the resulting geometry matches the restored device. Preserve
the first lower refusal. Visit the profile's unavailable blocks in
ascending order. Require each unavailable data block to be excluded
by the supplied ledger. An exclusion refusal names the block and wraps
`ErrUnfencedUnavailableBlock`. A refused open returns a zero value.

The recovered value retains the detached device and immutable fences.
Media observation and logical reads have the existing raw read result
and ownership contract. Current live owners are readable under the
fixed profile at open. The exposed erase transition can change only
a block with an incomplete erase, which has no live owner.

An erase retry first uses the existing composed data-erase guard.
Check the target's current incomplete flag and return
`ErrNoInterruptedErase` for a completed target. The initial protected
window supplies the unique authority and roles for every admitted
incomplete target. The recovered value only changes raw data blocks
through this retry, so no operation can replace the metadata or
invalidate its authority. Delegate the requested cut and receipt to
the existing raw erase operation. A refusal returns the input value
and zero receipt. A valid cut returns a new value with the same
fences. A completed target leaves its incomplete state even when the
acknowledgement was lost. A second resume attempt then refuses.

Verify two interrupted targets, nonadjacent metadata, immutable
observations, typed invalid ledger and unfenced-unavailable failures,
and retirement/reservation refusals before cut validation. Exercise
shorter and longer prefix retries and reopen their raw outcomes.
Complete one target with a lost acknowledgement and verify immediate
and post-reopen refusals without affecting the other target. Use
ordinary logical reads to check the surviving owner across all cuts.
Run both command lists, race, vet, guided inputs and clean controls
for bypassing a fence or retrying a completed generation.

## Local verification

The implementation is in `2a041b8784f`. An independent caller checked
378 real two-target retry and reopen histories. It matched captured
bytes, exact progress, immutable prior values, unchanged live data,
both protection fences and completion with lost acknowledgement.
The independent caller passed race and vet.

Both command lists passed at 95.1% statement coverage with race and
vet. Module tidy, 100,000 guided inputs and all 46 mutation controls
passed. All 6,012 graph rows and 6,011 Linux recipes stayed
byte-identical.
