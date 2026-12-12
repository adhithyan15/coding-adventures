# DB05e4c10c3g7b — Resume one warm displaced checkpoint lead erase

Apply one erase cut to the incomplete displaced checkpoint lead of the
retained Go relocation device. Qualify that value with `QualifyWarm`
and call its ordinary `EraseBlock` once for the admitted lead.
[Warm qualification](DB05e4c10c3g7a-go-ftl-qualify-warm-checkpoint-lead-resume.md)

## Native boundary

Add `ftl-checkpoint-displaced-lead-resume` with `Resume`. Accept the
same device, layout, ledger, profile, ordered bank lists, and erase cut as
the initial lead erase. Return the latest `ftlnandrelocation.Device`, a
result carrying the existing scalar qualification, `Attempted bool`,
and exact lower `EraseReceipt`, and the exact error.

When qualification refuses, return the input device and zero result.
Otherwise set `Attempted` and apply exactly one cut to the qualified
lead on that same device. Return its lower device, receipt, and error
unchanged. Retain the qualification after a lower refusal. The caller
keeps the input state stable through the synchronous call.

| Second cut | Effect on the already incomplete lead |
|---|---|
| BeforeAccept | Keep bytes, markers, the incomplete flag, wear, and page roles. |
| AfterPrefix(q) | Erase the first q pages and keep the incomplete flag, wear, and roles. Existing erased pages stay erased even when q is smaller than the first prefix. |
| AfterMedia | Erase all pages, clear the flag, increment wear once, and release the exact page-map extent. The acknowledgement is false. |
| Complete | Apply the same durable effect. The acknowledgement is true. |

The lower erase owns cut validation, the active evacuation fence, role
checks, and error order. Retain its zero receipt and unchanged state on
refusal. Cold reconstruction and progression through other displaced
blocks use separate operations.

## Evidence

Use the real initial lead-erase operation in both orientations, with
nonzero predecessor wear and a data owner outside the metadata partition.
For each valid initial prefix use the returned device for every valid
second cut. Compare an independent whole-device model of page bytes,
markers, the incomplete flag, wear, owner mapping and roles. Check exact
receipts and original input snapshots. Mount the final capture and verify
the same successor, live owners and last replayed record.

Check first cuts that erase every committed marker in the lead. Exercise
qualification refusal without a lower attempt and an invalid second cut
after valid warm qualification. Use `BeginEvacuation` and an interrupted
`FinishEvacuation` for a separate active-and-incomplete fixture. Its
ordinary resume must return `ErrEvacuationActive` before an invalid
cut, with no media, page-role or active-fence change.

Keep named controls for using the wrong target, returning the old device,
inventing acknowledgement, and bypassing warm qualification. Run both
build recipes, offline tidy, native race and vet, 100,000 guided inputs,
Linux/386 execution and Windows compilation.
