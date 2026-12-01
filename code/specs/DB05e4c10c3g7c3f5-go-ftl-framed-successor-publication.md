# DB05e4c10c3g7c3f5 — Plan a successor from validated checkpoint bytes

Reuse the existing authority publication order for a checkpoint whose
codec was selected before physical placement. Bind the exact frame length,
trailing checksum, and validated final sequence to the successor authority.
[Physical packing](DB05e4c10c3g7c3f4-go-ftl-checkpoint-physical-pack.md)

## Native boundary

Add one operation to `ftl-checkpoint-bank-publication-plan`.

```go
func ComposeFramedSuccessor(
    area ftlcheckpointlayout.Layout,
    bank ftlcheckpointlayout.Bank,
    generation uint64,
    frame []byte,
    mixedSequence uint64,
    suffixSlots int64,
    predecessor Predecessor,
) (Plan, error)
```

The caller supplies a codec-validated canonical frame and the exact mixed
sequence of that frame. It keeps the input stable through the call. The
higher publication adapter owns that validation.

Reserve space for the supplied frame and suffix through the existing
layout, preserving its exact error and returning a zero plan on refusal.
Prepare its fragments with `PackFrame`. Then use the existing
version-two authority encoder with the reserved bank, generation,
validated sequence, actual frame length, trailing four-byte checksum
value, and predecessor evidence. Preserve the exact lower error and
return a zero plan on refusal.

Return the same owned plan shape as `ComposeSuccessor`. Fragment writes
follow the reserved order. The final write is the guarded authority.
Suffix coordinates follow it and belong to the caller. Share the common
authority and physical write assembly. Existing `Compose` and
`ComposeSuccessor` keep their original typed codec, capacity and
error order. A separate operation issues the planned NAND commands.

## Evidence

Compare the exact output against `ComposeSuccessor` for canonical
version-one records, both bank orientations, and generation and capacity
limits. Use independent canonical version-two frames at multiple sizes.
Match their stored fragment bytes, authority trailer, rank and predecessor
fields exactly. Check short, oversized, invalid-bank, bad-suffix and
generation refusals, including cases with multiple invalid inputs,
and prove plans are detached from each other and from the frame input.
Apply actual page-program cuts before the authority, on its terminal
prefixes, and after durability. Read version-one frames through the
existing reader and verify version-two bytes with physical assembly and
separate authority inspection. Keep controls
for publishing authority early and binding a different checksum.
Run both recipes, tidy, race, vet, consumer suites, 100,000 guided
inputs, Linux/386 and Windows AMD64 compilation.
