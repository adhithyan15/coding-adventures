# DB05e4c10c3g7a — Qualify warm resume of a displaced checkpoint lead

Use the Go relocation device returned by an earlier incomplete erase to
qualify another cut on its displaced checkpoint lead. The device still
holds the page roles that existed before the first cut. This read-only
operation establishes the exact target for the subsequent resume adapter.
[First displaced-lead erase](DB05e4c10c3g6-go-ftl-erase-displaced-checkpoint-lead.md)

## Native boundary

Add `ftl-checkpoint-displaced-lead-resume-qualification`.

```go
func QualifyWarm(
    device ftlnandrelocation.Device,
    metadata ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    profile nandinservicereadfaults.Profile,
    bankA, bankB []int64,
) (ftlcheckpointdisplacedleadqualification.Result, error)
```

The caller supplies the current retained device and keeps the inputs stable
through the call. Return a zero result with every refusal. Reuse the scalar
qualification shape. Its displaced generation comes from the selected V2
successor's predecessor evidence. The later adapter qualifies its own exact
input and applies one lower erase cut to that value.

## Decision order

1. Use `Device.ObserveMedia` once and mount that capture with captured
   checkpoint mount. Preserve exact lower errors. Return
   `ErrSelectedAuthorityNotVersionTwo` when the checked predecessor
   generation is zero.
2. Qualify the mounted durable owners against the captured media through
   `ftlterminalowner.QualifyImage`. Preserve the lower error.
3. Compose the metadata and retirement fences. Read the same device's
   detached compact roles with `Device.ObserveReclamation`. Verify geometry
   as at the metadata-device boundary. Check reserved blocks in ascending
   order and return exact `MetadataBlockHasOwners` for the first live owner
   in a reserved block.
4. Use the mounted partition to reserve the minimum frame in the bank
   opposite the selected authority. Read its first fragment block from
   the capture. An incomplete lead at its recorded predecessor wear is
   already supported by captured selection's exact leading-incomplete
   route. Preserve an earlier protected-read or mount refusal.
5. A stable lead at recorded wear returns `ErrLeadNotInterrupted`.
   For stable wear advanced exactly once, use a nonwrapping difference.
   An entirely erased lead returns `ErrLeadAlreadyErased`. A programmed
   marker or non-erased byte returns `ErrPredecessorEraseAdvanced`.
   Any remaining wear mismatch returns `ErrPredecessorLeadWearMismatch`.
   A matching incomplete lead at the ceiling returns `ErrEraseLimit`.
6. The exact lead's retained roles must all be Free or Stale and include
   at least one Stale page. Preserve `ftlnandrelocation.ErrIneligibleBlock`
   for failure. Return the same captured block and wear on success.

The initial erase qualifies a readable predecessor. Warm resume qualifies
its incomplete lead through the committed successor and the retained role
map. Cold reconstruction needs a separate provenance proof for erased page
roles, even when a successor's recorded wear matches the interrupted lead.

## Evidence

Use the actual initial erase in both bank orientations for every valid
incomplete prefix. Include a short checkpoint with two programmed slots
and a free suffix. A valid prefix can clear both programmed markers while
the saved device still holds the old Stale roles. Compare exact result,
original and returned media and role maps, and unchanged neighbors.

Exercise intact, completed, advanced with a spent page, wrong wear,
unavailable read, durable or live reserved owner, and incompatible ledger
states. Show that completed erase and lost acknowledgement have identical
media and cannot qualify for resume. Keep model checks and named controls
for the wrong bank, accepting stable media, dropping the evidence of an
erased Stale page, and skipping ownership or retirement. Run both build
recipes, offline tidy, native race and vet, 100,000 guided inputs, Linux/386
execution and Windows compilation.
