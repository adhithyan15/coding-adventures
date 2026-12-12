# DB13e4b3b3b2 — Prepare one persisted page retirement image

Apply a page's admitted live generation to its retirement
boundary. Encode the resulting state in the mapped ownership
cell so one later WAL transaction can publish it with the tree edit.
[Cell capture](DB13e4b3b3b1-go-storage-page-ownership-capture.md) · [Page lifecycle](DB13e4b3b1-go-storage-page-lifecycle.md) · [Retirement transaction](DB13e4b2-go-bplus-empty-leaf-retirement-transaction.md)

Add the Go package `storage-page-retirement-image`.

```go
type Plan struct {
    State storagepagelifecycle.State
    Image storagewalpreparecommit.PageImage
}

func Prepare(data storagepagelayout.Layout,
    managed, cells storagepageownershipplacement.PageRange,
    pageID int64, current storagepagelifecycle.State,
    expectedGeneration, epoch, commitLSN uint64) (Plan, error)
```

Resolve the cell ID using the existing placement contract. Apply
one retirement to the supplied lifecycle state, using the exact
expected generation, epoch and commit rank. Encode the new state
at the validated data page width and use the original managed page
ID inside the frame. Address the resulting WAL image to the mapped
cell ID. Preserve each first lower error and return a zero plan on
refusal. The image is a detached full page.

This preparation has no storage effects. A transaction caller
holds the stable interval that supplied the live state and actual
Ready epoch and commit rank. The following transaction-admission
step qualifies those observations against the current device.

Compare exact bytes and placement from an independent frame and
lifecycle model. Cross stale generations, vacant and reusable
states, invalid reservation aliases, zero and maximum ranks, page
width refusal and mapped cell zero. Decode for both original and
wrong identities, and check detached results. Use both build lists,
race, vet, tidy, 386, guided inputs and clean controls for encoding
the cell instead of the managed identity and bypassing generation
admission.
