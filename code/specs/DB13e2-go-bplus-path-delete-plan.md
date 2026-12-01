# DB13e2 — Plan one B+ leaf deletion through the captured path

A B+ separator establishes an inclusive lower bound for its right
child. Removing a key within that interval preserves routing bounds.
Plan a single leaf edit while keeping the catalog, parent images,
and leaf successor addresses intact. Rebalancing and reclaiming
pages have separate contracts.
[Path admission](DB13c7c1-go-bplus-path-admission.md) · [Leaf delete](DB13e1-go-bplus-leaf-delete.md) · [Whole-image validation](DB13d1-go-bplus-image-validation.md)

Add the Go package `storage-bplus-delete-plan`.

```go
type Result struct {
    Removed bool
    Images  []storagewalpreparecommit.PageImage
}

func Delete(snapshot storagebpluscataloglookup.Snapshot, key []byte) (Result, error)
```

Validate the captured catalog and route for this key first. Preserve
its exact refusal, including a vacant catalog or a malformed path.
Apply the canonical leaf deletion to the selected leaf. Preserve its
exact error. A miss returns the zero result. On success return a single
owned page image addressed to the captured leaf ID and set `Removed`.
All refusals return the zero result. The operation reads no device and
preserves its inputs.

This plan permits a root or other leaf to become empty. A reachable
empty leaf retains its next pointer and inherited range. No parent is
edited, no reachable page is freed, and no separator is tightened.
The captured path must remain stable for the call. The later commit
adapter will obtain it in one serialized device interval.

Exercise a root leaf, multiple internal levels, equality at the right
child's lower bound, and an emptied nonroot leaf. Reapply the exact
planned image to a separately encoded tree and compare validated
structure, point reads and ordered scans with an independent map.
Cross malformed paths, missing keys, aliased query bytes and detached
returned images. Run both lists, race, vet, guided inputs and clean
controls for editing the wrong page and skipping path admission.

## Local validation

Commit `de66eada371` matched 3,584 independently encoded whole-tree
route decisions, including 1,024 exact leaf removals. Applying the
returned leaf left the full tree valid and preserved parent and
catalog bytes. The native fixture checked lower-bound equality,
point lookups, the ordered scan and a nonroot empty leaf.

Both build lists reached 87.5% statement coverage on Linux. The
remaining statement forwards a leaf-delete error after path admission
has decoded the same stable leaf image. Race, vet, tidy, Linux/386,
100,000 guided inputs and both named mutation controls passed. The
build graph gained only this package and its 25 expected edges.
