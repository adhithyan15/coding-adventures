# DB05e4c10c3g1 — Mount a versioned FTL checkpoint from one captured NAND image

Use one detached physical capture for the protected page reader, the
leading erase observation, and the mounted result. Bind the selected
checkpoint's dimensions to the captured device.
[NAND checkpoint mount](DB05e4c10c3e-go-ftl-mount-versioned-checkpoint.md) ·
[Protected slot capture](DB05e4b4-go-ftl-capture-quiet-checkpoint.md)

Add `ftl-checkpoint-captured-mount`.

```go
type Result struct {
    Area    checkpointlayout.Layout
    Mounted bankmount.VersionedState
}

func Mount(media relocation.MediaObservation, metadata metadatalayout.Layout,
    profile readfaults.Profile, bankA, bankB []int64) (Result, error)
```

Validate the metadata fence, captured block count and pages per block,
the fixed 53-byte metadata page width, and the matching read profile in
that order. Preserve the lower unconfigured profile error. Construct the
exact partition with `checkpointlayout.New` and preserve its first error.
Bind the `MountVersioned` reader to the selected physical slot in that
capture via `ObserveRawSlot`. Keep physical read faults, block state and
per-page width checks in the established order. Run the observer against
the same capture and expose only the leading block's completed erase
count and incomplete flag to the selector. Bounds checks precede access
to the captured block slice.

Require the mounted logical and physical counts to match the capture
before returning the result. Return the exact typed error and zero
result on refusal. The caller keeps the input capture stable for the
duration. The output owns the decoded state and bank partition. Later
replacement will bind its predecessor tuple to this same physical image.

Cross both orientations, actual zero-page and later-prefix erases,
lost erase acknowledgements, skipped obsolete suffixes, protected
hard faults, unrelated incomplete blocks, selected-suffix read faults,
and mismatched capture, partition, profile or mounted geometry. Compare
the complete captured image before and after each call and verify result
ownership. Run both lists, race, vet, tidy, 386, guided inputs and
controls for reading unprotected bytes or ignoring the physical count.
