# DB05e4c10c3g5 — Qualify a displaced checkpoint lead

Add a read-only Go qualification of the first erase block in the predecessor
bank named by a selected committed version-two checkpoint successor. The
result carries evidence from one device value and one captured media
observation. E235 owns fresh capture, live binding, physical erase, restart,
and remaining-block progression.
[Successor publication](DB05e4c10c3g4-go-ftl-publish-protected-successor.md)

## API

Add `ftl-checkpoint-displaced-lead-qualification`.

```go
type Result struct {
    SuccessorBank       ftlcheckpointlayout.Bank
    SuccessorGeneration uint64
    DisplacedBank       ftlcheckpointlayout.Bank
    DisplacedGeneration uint64
    LeadBlock           int64
    PriorCompletedErases uint64
}

func Qualify(
    device ftlnandrelocation.Device,
    metadata ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    profile nandinservicereadfaults.Profile,
    bankA, bankB []int64,
) (Result, error)
```

Every refusal returns a zero `Result`. Keep all inputs stable for the
synchronous call. The result contains scalar evidence.

## Decision order

1. Capture once with `Device.ObserveMedia`. Preserve its exact error.
2. Mount the capture with `ftlcheckpointcapturedmount.Mount`. Preserve its
   geometry, selection, protected-read, and selected-suffix replay errors.
3. When `Mounted.PredecessorGeneration == 0`, return
   `ErrSelectedAuthorityNotVersionTwo`. The existing versioned mount returns
   zero predecessor fields for version-one authority and decodes the exact
   predecessor generation and lead wear for version two.
4. Validate selected durable owners against the capture with
   `ftlterminalowner.QualifyImage`, preserving exact errors such as
   `ftlterminalowner.ErrMetadataOwner`.
5. Compose metadata and retirement fences with
   `ftlmetadatafences.ObserveFences(metadata, ledger)`, then require device
   reclamation geometry to match those fences using the same check as
   `ftlmetadata-device`. Preserve the lower geometry/fence error.
6. Scan the fence's metadata blocks in ascending block order with
   `device.LivePagesInBlock`. Preserve each exact lower error. For the first
   nonzero count return `ftlmetadatadevice.MetadataBlockHasOwners{Block: n}`.
   This checks the live page map in addition to selected durable owner
   evidence.
7. Read the opposite bank from the same captured observation with
   `ftlcheckpointbankreader.ReadVersioned`, using a callback backed by
   `ftlmetadataslotreader.ObserveRawSlot`. Preserve the first protected-read
   or bank-decode error. Require a complete candidate before accepting it as
   the displaced generation.
8. If the candidate is absent, reserve the displaced bank with the minimum
   supported checkpoint-frame length to identify its first fragment block.
   If that protected read reported an incomplete erase, the exact lower
   `ftlmetadataslotreader.ErrIncompleteErase` already takes precedence.
   - If wear is unchanged from the successor's recorded predecessor lead wear,
     return `ErrPredecessorAbsent`.
   - If wear advanced by exactly one, computed only after checking
     `observed > recorded`, inspect the entire captured lead block. When every
     page is unprogrammed, all bytes are `0xff`, and the block is not marked
     incomplete, return `ErrLeadAlreadyErased`. Otherwise return
     `ErrPredecessorEraseAdvanced` to report the observed wear increment.
   - For any other wear difference, return `ErrPredecessorLeadWearMismatch`.
9. For a complete candidate, require its authority generation to equal the
   selected successor's `PredecessorGeneration`; otherwise return
   `ErrPredecessorGenerationMismatch`. A predecessor may use version one or
   version two. `ReadVersioned` must fully validate its authority and
   checkpoint, including version-two predecessor fields where present.
10. Use the candidate checkpoint length and captured checkpoint layout to
    locate the first fragment block. Require its captured completed-erase
    count to equal the successor's recorded predecessor lead wear, or return
    `ErrPredecessorLeadWearMismatch`. A matching lead at
    `media.MaxCompletedErases` returns `nandblockerasecuts.ErrEraseLimit`.
    Otherwise return the scalar result with `PriorCompletedErases` equal to
    the captured and recorded count.

Include intersecting invalid cases that exercise this precedence.

## Fixtures and acceptance

Build real `ftlnandrelocation.Device` fixtures using the existing eight-block,
eight-page checkpoint geometry, banks A `[0,2]` and B `[1,3]`, real encoded
checkpoint records, and distinct lead wear from the bank-replacement tests.
Use `ftlcheckpointbankpublish.PublishSuccessor` and
`ftlmetadatadevice.ProgramCheckpointSlot` to create both orientations, a
version-one predecessor, a version-two predecessor in a 1→2→3 history, and a
committed authority whose acknowledgement was lost. Include a syntactically
valid selected V2 with wrong opposite generation and one with wrong recorded
wear. Cover an actual interrupted erase, a completed erase, advanced wear
with a spent page, and an absent opposite candidate with unchanged wear.
Exercise a selected durable owner and an actual live page-map owner in
reserved metadata, each incompatible ledger state, and a matching lead at
the erase ceiling. Verify full device snapshots are identical
before and after every call. The incomplete read must preserve its exact lower
error. Establish the completed-lead refusal from the whole block image.

Use named controls that choose the selected bank, ignore recorded wear, treat
an incomplete or advanced-but-not-erased lead as a fresh erase opportunity,
or omit the current owner/retirement checks. Run the package's standard Go
build, race, vet, tidy, guided and portable gates when implemented.
