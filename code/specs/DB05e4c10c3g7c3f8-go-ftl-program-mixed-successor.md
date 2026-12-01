# DB05e4c10c3g7c3f8 — Validate and program a mixed-version successor

Publish a canonical successor in either FTLC format. The codec supplies
the exact final mixed sequence. The bank publisher owns erased-page
preflight, program order, and receipts.
[Mixed codec](DB05e4c10c3g7c3f2-go-ftl-mixed-checkpoint-codec.md) · [Framed publisher](DB05e4c10c3g7c3f7-go-ftl-program-framed-successor.md)

## Native boundary

Add Go `ftl-checkpoint-mixed-publish`.

```go
func PublishSuccessor(
    area ftlmetadatacheckpointlayout.Layout,
    bank ftlmetadatacheckpointlayout.Bank,
    generation uint64,
    frame []byte,
    suffixSlots int64,
    predecessor ftlcheckpointbankpublicationplan.Predecessor,
    read ftlcheckpointbankreader.ReadPage,
    program ftlcheckpointbankpublish.ProgramPage,
) (ftlcheckpointbankpublish.Receipt, error)
```

Decode the checkpoint with the mixed codec first. An invalid frame
returns the exact codec refusal and zero receipt before touching media
or examining the other publication arguments. Forward the original
validated frame and its final sequence to `PublishFramedSuccessor`.
Pass the arguments and lower receipt or error unchanged.

The caller holds exclusive media access and keeps its input stable
through the call. The target is one bank. Selection between banks and
recovery of interrupted erases remain separate contracts.

## Evidence

Use actual NAND program cuts and public mixed-bank readback for canonical
v1 and v2 frames in either orientation. Match the same physical writes
and coordinates as the mixed planning package. Cover an unknown version,
a bad CRC before a nil or dirty media argument, lower read and program
refusals, spending a fragment, and loss of response at the authority
commit marker. Confirm the lookup at that final durable cut despite a
lower unacknowledged receipt. Keep controls for skipping mixed codec
admission and forwarding the wrong final sequence. Run both recipes,
offline tidy, race, vet, 100,000 guided inputs, Linux/386 and Windows AMD64
compilation.
