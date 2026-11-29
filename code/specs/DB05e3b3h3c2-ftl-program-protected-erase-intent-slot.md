# DB05e3b3h3c2 — Program an erase intent in a protected metadata slot

Write one [erase-intent payload](DB05e3b3h3c1-ftl-encode-erase-intent-slot.md)
into the device's reserved metadata region. Reuse the qualification and
physical write transition of the
[protected mapping writer](DB05e2b2d3b-ftl-protected-metadata-program.md).

Expose a sibling operation in the existing Go `ftl-metadata-device`
package.

```go
func ProgramEraseIntentSlot(
    device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    profile nandinservicereadfaults.Profile,
    block, page int64,
    intent ftleraseroleevidence.RetainedIntent,
    cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.UnownedProgramReceipt, error)
```

Qualify the slot first with the existing ordered guard. It checks the
composed device, layout, ledger and read profile geometry, then the
signed coordinates, reservation and ownership in ascending reserved-block
order. Apply the existing profile read check, then encode the
erase-intent payload. Pass the fixed payload to `ProgramUnownedPage`
and forward its result. Each earlier refusal returns the supplied
device, a zero receipt and the original error. The record carries the
target erase identity. A subsequent controller transition ties that
identity to the command that uses the durable journal record.

Verify the existing mapping producer's cases and this entry point's
complete device states with an independent model. Check preserved
logical ownership, unrelated blocks and independent prior device values.
Exercise both out-of-range coordinates, an owner in a different reserved
block, a read refusal, invalid record fields and raw program errors
together to pin precedence. Replay all 56 cuts through protected
programming and read the terminal slot with the mixed reader. A fully
persisted frame with an erased marker is spent. A successful
unacknowledged after-media write is committed.

Check the actual slot width and erase-generation evidence, busy or
incomplete blocks, the manifest and local module closure. Run both
recipes, race, vet, bounded guided inputs and mutation controls for
skipping protection and allowing a torn prefix to commit.

## Local evidence

Commit `bf910423b87` matched 13,440 independent decisions across all
56 cuts, with the complete device image, receipt, logical ownership
and mixed record readback. Fourteen combined-fault cases pinned the
first refusal. The model varied observed metadata generations and
encoded target generations independently.

The emitted command list passed at 96.9% statement coverage, with
race, vet and a clean module tidy. The package passed 100,000
coverage-guided inputs and all 28 mutation controls. Linux/386 passed
under QEMU and the Windows/amd64 test binary compiled.

The three mixed record dependencies in the metadata device row were
the sole graph change across 6,002 rows. All 6,001 Linux recipe rows
matched the previous export.
