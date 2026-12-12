# DB05e4c10c3g7c3f6 — Validate a checkpoint before successor placement

Plan a successor for either admitted FTLC wire format. The selected codec
owns checksum and typed record validation. The physical planner owns
reservation, terminal commit markers, and authority placement.
[Mixed codec](DB05e4c10c3g7c3f2-go-ftl-mixed-checkpoint-codec.md) · [Framed plan](DB05e4c10c3g7c3f5-go-ftl-framed-successor-publication.md)

## Native boundary

Add Go `ftl-checkpoint-mixed-publication-plan`.

```go
func ComposeSuccessor(area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, frame []byte, suffixSlots int64, predecessor ftlcheckpointbankpublicationplan.Predecessor) (ftlcheckpointbankpublicationplan.Plan, error)
```

Decode the supplied frame with the existing mixed codec. On refusal, return
the zero plan and the exact codec error before consulting layout or authority
fields. On success, pass the original validated frame and decoded mixed sequence
to `ComposeFramedSuccessor`. Preserve its exact plan or refusal. The caller
keeps the input stable through the call. The returned plan owns its page bytes
and suffix positions.

A plan contains only the chosen bank's coordinates. Its authority is last and
binds the frame's actual length, stored trailer, and final mixed sequence.
The application of physical write cuts and selection between banks remain
separate operations.

## Evidence

Compare plans for independent FTLC v1 and v2 vectors in both bank orientations,
with exact authority generation, predecessor wear, frame length, checksum
trailer, final sequence and suffix positions. A canonical v1 plan matches the
existing version-two-authority typed planner. For each codec, apply actual
program cuts to the planned pages and verify one-bank readback after the
authority commits. Include prior absence, malformed frame inputs,
competing invalid layout or predecessor evidence, bounds, and detached outputs.
Keep controls for ignoring a mixed codec error and supplying the wrong
final sequence. Run both recipes, offline tidy, race, vet, 100,000 guided
inputs, Linux/386, and Windows AMD64 compilation.
