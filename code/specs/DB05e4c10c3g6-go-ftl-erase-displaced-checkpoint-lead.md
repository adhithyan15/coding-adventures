# DB05e4c10c3g6 — Erase one qualified displaced checkpoint lead

## Scope

Add `ftl-checkpoint-displaced-lead-erase` to begin reclamation of an intact
predecessor checkpoint lead. It composes the read-only E234
[`ftl-checkpoint-displaced-lead-qualification.Qualify`](DB05e4c10c3g5-go-ftl-plan-displaced-checkpoint-lead.md)
result with one `ftlnandrelocation.Device.EraseBlock` call. Later slices own
resume and progression through the other displaced blocks.

The call is synchronous. The caller keeps the device and qualification inputs
stable and serializes access through return. E234 captures the input device
once. E235 then applies the erase to that same immutable device value.

## API

```go
type Result struct {
    Qualification ftlcheckpointdisplacedleadqualification.Result
    Attempted     bool
    Erase         ftlnandrelocation.EraseReceipt
}

func Erase(
    device ftlnandrelocation.Device,
    metadata ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    profile nandinservicereadfaults.Profile,
    bankA, bankB []int64,
    cut ftlnandrelocation.EraseCut,
) (ftlnandrelocation.Device, Result, error)
```

Call E234 `Qualify` once. A qualification refusal returns the input device,
zero Result, and the exact error. Otherwise set `Attempted=true`, call
`EraseBlock` once on `Qualification.LeadBlock`, and return its device,
receipt, and error unchanged. Retain the scalar qualification in Result even
when the lower erase refuses. `Attempted` distinguishes a lower BeforeAccept
call on block zero from refusal before the lower call.

Every lower cut returns its exact latest device and receipt. BeforeAccept
returns a device whose observed media and page-map snapshot equal the input,
plus the exact lower receipt. For block zero that receipt may be all
zero-valued, which is why `Attempted` is explicit. AfterPrefix returns the
partial media, incomplete marker, unchanged completed wear, and a receipt
with neither release nor acknowledgement. AfterMedia returns the fully
erased block, released map extent, and incremented wear with no error and
`Acknowledged=false`. Complete returns the same physical state with
`Acknowledged=true`. Invalid cuts and lower validation refusals return the
lower zero receipt/error and unchanged input device.

## Qualification and lower roles

E234 establishes the selected V2 successor, displaced bank, lead block,
generation, recorded wear, mounted dimensions, durable-owner validity,
metadata and retirement fences, absence of metadata-page live owners, and a
matching opposite checkpoint candidate. E235 must preserve that exact
qualification and ordering.

Checkpoint slots are programmed through unowned-page writes, which mark them
Stale in the page map. Therefore an intact programmed predecessor lead has a
real stale page. E234 proves no reserved metadata page is Live. `EraseBlock`
remains authoritative for its ordinary role rule: every target page must be
Free or Stale, at least one must be Stale, and no target page may be Reserved
or Live. It also preserves active-evacuation, device geometry, block index,
erase profile, block shape, wear, cut, and erase-ceiling precedence. E235
must not manufacture stale status or weaken those checks.

## Cold selection after the one erase

Only the displaced predecessor lead changes. The selected successor bank
remains byte-for-byte intact.

| Cut | Returned physical state | Expected versioned cold mount |
| --- | --- | --- |
| BeforeAccept | Input bytes, roles, and wear unchanged | Select the committed successor by generation |
| AfterPrefix, `0 <= prefix < pagesPerBlock` | Exact erased prefix, incomplete marker, prior completed wear | Select the successor using its matching predecessor-lead evidence |
| AfterMedia | Entire lead erased, wear advanced once, incomplete clear, acknowledgement false | Select the successor as sole committed authority |
| Complete | Same complete physical erase, acknowledgement true | Select the successor as sole committed authority |

Each invocation applies at most one erase cut. A later operation resumes an
interrupted erase. Test cold selection separately after every valid cut.

## Errors

Preserve lower errors unchanged.

1. Any E234 refusal is returned before `Attempted`, including captured mount,
   selection/replay, terminal-owner, metadata-fence, page-map-owner,
   predecessor generation/wear, and erase-ceiling refusals.
2. After qualification, return the exact `EraseBlock` error with
   `Attempted=true`. The lower operation checks geometry, profile, and block,
   followed by active evacuation, role checks, NAND block/count/cut validation, and
   erase-ceiling refusal.
3. Valid AfterPrefix and AfterMedia cuts return nil error. The acknowledgement
   field alone records whether the caller received an acknowledgement.

An ineligible block retains the lower `ftlnandrelocation.ErrIneligibleBlock`.

## Real fixtures and controls

Use real E234 eight-block media, banks `[0,2]` and `[1,3]`, both orientations,
normal checkpoint publication, and a nonzero predecessor lead wear in at
least one case. Include ordinary data owners in nonmetadata blocks with a
valid empty ledger. Ensure the actual committed predecessor page makes the
lead stale through the normal publisher path.

For both orientations, exercise BeforeAccept, every valid AfterPrefix value,
AfterMedia, and Complete. Use an independent whole-device model to compare bytes, markers, wear,
quarantine, page roles, owners, and geometry. Compare the input snapshot. Check exact receipts and cold selected generation after every
successful cut.

Construct lower refusals after successful qualification with an invalid cut
and verify `Attempted=true`, retained Qualification, zero lower receipt, and
unchanged device. Exercise active evacuation only if public operations can
construct it without invalidating E234 qualification. Separately test E234's
constructible incomplete-lead, completed/advanced-lead, owner, retirement,
and protected-read refusals. These must return zero Result, no lower call,
and unchanged device.

Keep named controls for selecting the wrong lead, losing the returned
device, inventing acknowledgement, and bypassing E234 protection. Run both
Go build recipes, offline tidy, race, vet, 100,000 guided inputs, Linux/386
execution, and Windows/amd64 compilation.

## Separate all-Free gap

The lower erase intentionally rejects all-Free blocks, and ordinary cold
restore requires stale-page evidence for an interrupted erase. This is
compatible with an intact checkpoint lead because its committed page is
Stale. A future authorized all-Free metadata erase requires its own lower
effect and matching restore proof.
