# DB05e2b2b2b2 — Preserve metadata during one retirement copy

Add a Go operation to `ftl-metadata-device` that accepts the immutable
current device, its installed metadata layout, the retirement ledger,
the draining target's block ordinal, and one program cut.
[Host write boundary](DB05e2b2b2a-ftl-metadata-fenced-writes.md) · [Copy destination fence](DB05e2b2b2b1-ftl-retirement-copy-fence.md)

```go
func CopyNextData(device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger, block int64,
    cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.EvacuationCopyReceipt, error)
```

Use the same fence observation and exact device geometry qualification
as the host write. Fence errors precede device geometry, and both
precede the draining target or cut. Call `CopyNextExcluding` with the
observed metadata block mask. The controller adds its ledger protection
and the current device adds active and incomplete erase exclusions.
Forward its exact result. Return the prior device and zero receipt on
every refusal. The current and returned devices preserve all reserved
metadata bytes and program markers.

Check aligned and incompatible geometries, several retained layouts,
the first incompatible reserved block, invalid and available targets,
readable draining targets, and routes where a metadata block holds the
lowest free physical destination. Test all cuts, empty and insufficient
capacity, and replanning after a spent destination. Compare full states
and receipts with a separate physical-order model and the admitted
controller operating on the equivalent explicit mask. Run independent
and native bounded cases, seeded histories, fuzz, mutation checks, race,
vet and architecture verification. Keep the binding's data-ownership
qualification and reserved physical program transition in their own
backlog items.

## Go verification

The independent physical-order and state model matched 2,483,715
decisions. It accepted 1,887 cuts and matched 2,481,828 typed refusals.
It compared the exact explicit-mask controller and checked every
reserved page's bytes and marker. A targeted history combined a
programmed metadata block, active evacuation, incomplete erase and
a spent destination. The following copy published before it could
acknowledge to the caller. The runtime SHA-256 is
`065825c3553c380a2808d3b6364b95fb2ce3b165b809d473fd225204c2d60b2d`.

Both command lists passed on Linux with 100% statement coverage,
race and vet. The host-write and retirement-copy fuzz targets each
passed 100,000 inputs. All seven modified versions failed their
intended assertions and the clean control passed. Linux/386 ran
in QEMU and the Windows/amd64 test binary compiled. Native Windows
execution is pending.

The emitted recipe passed from a clean path with spaces. Across 5,973
package nodes, the only graph changes are the three new manifest edges
of `go/ftl-metadata-device`. All 5,972 Linux recipes match the baseline.
