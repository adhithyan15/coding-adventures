# DB05e2b2b2a — Apply the metadata reservation to one host write

Use the admitted metadata and ledger fences when a data write selects a
free physical page. Compose their pure observation and the existing
relocation-device write with an external exclusion mask. [Block fences](DB05e2b2b1-ftl-metadata-fences.md) · [External write fence](DB05d2b2a-ftl-external-write-fence.md)

```go
func WriteData(device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    logical int64, payload []byte,
    cut ftlnandrelocation.Cut) (ftlnandrelocation.Device, ftlnandrelocation.Receipt, error)
```

Add `ftl-metadata-device` in Go. Call `ObserveFences` on the supplied
layout and ledger and forward its typed refusal first. Require the
current device's configured erase-block width and block count to match
the fences. Return `ErrGeometryMismatch` for a mismatch. Expand the
combined `DataExcluded` mask once into physical page order. Then use
`Device.WriteExcluding` with the original write inputs.

The device applies its active evacuation and incomplete-erase
exclusions in addition to these caller masks. Forward its exact outcome
and receipt. Every refusal returns the original device and zero
receipt. Successful commands preserve the caller-held layout, ledger,
prior device and requested bytes. A data write preserves the bytes and
program markers in every metadata block. The caller supplies the layout
installed for this device. A later adapter will establish that pairing
from protected region evidence.

Test all cut kinds against an independent free-page oracle. Exercise
nonzero reserved blocks, active evacuation, incomplete erase, all data
blocks unavailable, and publication before acknowledgement. Verify
full before and after state, allocation skipping, prefix consumption,
receipt accuracy, and geometry preconditions. Observe retained states
and replan after each cut. Use bounded and seeded histories, fixed fuzz,
named mutations, both command lists, race, vet and architecture checks.

The next adapter will apply the same reservation to retirement copies.
It will also qualify metadata slot reads against the protected region.

## Go verification

The independent allocator and state oracle matched 947,814 decisions
across block widths one through three, block counts two through four,
all proper nonempty metadata masks, all four ledger states per block,
progressive physical occupancy and every write cut. It accepted 17,346
commands and matched 930,468 typed refusals, including the first metadata
conflict. Targeted histories combined an active evacuation, incomplete
erase, a programmed metadata page and a factory-bad block. A spent
destination forced the next write to replan, and a media-ready write
published its new owner before acknowledgement. The runtime SHA-256 is
`a622e339eb70cc3ba165c6e7f0796a906169623277df43851f2d48d985fa79cf`.

Both command lists passed with 100% statement coverage, race and vet on
Linux. The exact package passed 100,000 fuzz inputs and four
clean-controlled mutation checks. Linux/386 tests ran in QEMU and a
Windows/amd64 binary compiled. Native Windows execution is pending.

The emitted Go tests and vet passed in a clean path with spaces. The
graph has 5,972 package records and 5,971 Linux recipes, with only this
package, its manifest dependencies and its emitted commands added.
