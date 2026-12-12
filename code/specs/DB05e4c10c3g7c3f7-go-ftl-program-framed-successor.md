# DB05e4c10c3g7c3f7 — Program an already validated checkpoint successor

Apply a framed successor plan through the existing whole-bank preflight
and guarded program sequence. The physical write uses the validated
frame's actual length. Authority becomes visible only after all
fragment programs preceding it.
[Framed plan](DB05e4c10c3g7c3f5-go-ftl-framed-successor-publication.md)

## Native boundary

Extend Go `ftl-checkpoint-bank-publish`.

```go
func PublishFramedSuccessor(
    area ftlmetadatacheckpointlayout.Layout,
    bank ftlmetadatacheckpointlayout.Bank,
    generation uint64,
    frame []byte,
    mixedSequence uint64,
    suffixSlots int64,
    predecessor ftlcheckpointbankpublicationplan.Predecessor,
    read ftlcheckpointbankreader.ReadPage,
    program ProgramPage,
) (Receipt, error)
```

The caller supplies a canonical, codec-validated frame and its exact
final mixed sequence. It keeps the frame stable while planning and
owns exclusive media access for the whole operation.

First produce `ComposeFramedSuccessor` and forward a planning refusal
with a zero receipt. Then use the existing callback checks and full
bank erased-page preflight. The preflight uses the actual planned frame
length, every reserved fragment, the authority, and every physical
suffix coordinate in that bank. It reads each coordinate in order
before invoking any program callback. Return the existing exact
geometry, callback, envelope, and non-erased refusals.

Program the detached plan writes in their original order. Count every
attempt and every acknowledged callback. Return the exact first callback
error or existing `ErrProgramUnacknowledged` and the observed prefix
receipt. The legacy Publish and PublishSuccessor entry points keep their
existing version-one declaration and callback/error order.

## Evidence

Compare framed and typed v1 receipts, exact program bytes and read order.
Use independent canonical v2 frames and real NAND cuts on the first,
middle, final fragment and authority. Check scope across both banks,
every suffix coordinate, lower read and program refusals, and the exact
durability boundary at the final authority marker. Preserve original
codec errors and nil-callback ordering on the legacy paths. Keep
controls for early authority and skipping the suffix preflight.
Run both recipes, tidy, race, vet, consumer suites, 100,000 guided inputs,
Linux/386 and Windows AMD64 compilation.
