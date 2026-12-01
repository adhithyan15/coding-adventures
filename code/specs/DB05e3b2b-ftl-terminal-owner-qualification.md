# DB05e3b2b — Qualify one replay owner against terminal NAND

Take one surviving owner from logical replay and compare it with its
physical slot in the ordered NAND observation. The result identifies a
readable owner or a matching owner on a permanently unreadable block.
The recovery coordinator can use the latter outcome to decide whether
to append an explicit loss record. Put this operation in the small
Go package `go/ftl-terminal-owner`.
[Replay owners](DB05e3b1-ftl-replay-owner-state.md) · [Physical capture](DB05e3b2a-ftl-physical-media-capture.md)

```go
func QualifyOwner(
    media ftlnandrelocation.MediaObservation,
    layout ftlmetadatalayout.Layout,
    profile nandinservicereadfaults.Profile,
    owner ftlmappingreplayowners.Owner,
) (QualifiedOwner, error)

type QualifiedOwner struct {
    Owner ftlmappingreplayowners.Owner
    Kind  OwnerKind
    Bytes []byte
}
```

`OwnerKind` defines `ReadableOwner` and `UnreadableOwner` and reserves
zero for a refusal. A readable result contains a detached copy of the
selected page bytes. An unreadable result retains the same scalar
owner and has nil bytes. A refusal returns the zero result. The caller
keeps the inputs stable during the call and owns the observations
before and afterward.

Inspect evidence in the following order.

1. Read the layout dimensions and forward an unconfigured layout
   refusal. Require the media block count and width to match the layout.
   Require 1–64 logical pages, strictly fewer logical than physical
   pages, a byte width of 1–65,536 and a completed-erase ceiling of at
   most 9,007,199,254,740,991. Invalid media geometry has one typed
   refusal. Check the shape before multiplying or narrowing coordinates.
2. Require a configured read-fault profile with exactly the same block
   count and width. Forward the existing profile configuration refusal
   and use a distinct typed refusal for a geometry mismatch.
3. Check the logical address, then the physical ordinal, then a nonzero
   publication sequence. Distinguish these refusals. Derive the block
   and offset from the validated ordinal. Refuse an owner in a block
   reserved for metadata.
4. Require the selected block to contain exactly one row per page and
   have a completed-erase count at or below the ceiling. Require the
   selected page to have the declared byte width. Distinguish malformed
   physical evidence from a valid incomplete erase. Then require the
   exact recorded erase generation and a set program marker, in that
   order. Generation mismatch and a clear marker have distinct typed
   refusals. A set marker qualifies even for an all-ones page.
5. Apply the admitted read-fault check to the selected coordinates.
   Convert permanent unreadability to `UnreadableOwner`. Return
   `ReadableOwner` with detached bytes for a readable page.

This operation checks the selected block and page. Whole-image
validation handles other blocks, unrelated page rows, duplicates and
orphaned programs in the next item. An allocation ledger can fence a
block while its surviving owners remain readable during retirement.
The metadata layout and permanent read-fault profile govern this
qualification. Reopening and releasing space depend on later gates.
[Metadata reservations](DB05e2b2a-ftl-metadata-layout.md) · [In-service read faults](DB05d2c2-nand-in-service-read-faults.md)

Test composed traces produced by the real replay owner and current
device. Include a historical owner reclaimed after a later publication,
an all-ones live owner, an incomplete erase of a superseded block, a
live owner on permanently unreadable media and an owner in metadata.
Compare an independent decision model across bounded coordinates,
malformed selected evidence and simultaneous faults. Check signed and
maximum bounds, acknowledgement-independent generations, other-block
isolation, input retention and output detachment. Run both command
lists, fixed guided fuzz, clean-controlled mutations, race, vet,
architecture checks and the emitted recipe.

## Go verification

`go/ftl-terminal-owner` is locally qualified with runtime SHA-256
`79f906fe5db0464dd2e34e010af877729c49835bcf4bc8a02df4babefe259ea5`
and test SHA-256
`635c011a550d6afb6ec299ecf4e9ab1960023f9c50b05994d5f18b999d26fea3`.
The independent public model checked 25,310 decisions, including
507 readable owners, 474 permanently unreadable owners and 24,329
typed refusals. It used signed endpoint cases and the 128-page,
65,536-byte limit. The native suite included real superseding
publications, partial erases and erases with lost acknowledgement.

Both command lists ran on Linux with race and vet. Statement coverage
was 98.0% overall and 97.2% at the public entry point. Fixed guided fuzz
completed 200,000 calls. Four clean-controlled mutations witnessed
metadata exclusion, exact erase generation, typed unreadability and
detached read bytes. The Linux 386 binary ran under QEMU and the
Windows amd64 test binary compiled. Native Windows proof is pending.
The live graph adds one package and recipe, preserves all 5,983 earlier
graph rows and 5,982 earlier recipes, and exports no fixture edge for
this package. The emitted command list passed from a path with spaces.
