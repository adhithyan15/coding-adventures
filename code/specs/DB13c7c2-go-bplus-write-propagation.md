# DB13c7c2 — Plan B+ writes from a leaf back to the root

Apply one edit to a captured leaf. When it splits, propagate
its promoted separator only as far as the first parent with
room. A split of the old root also replaces the catalog root.
[Path admission](DB13c7c1-go-bplus-path-admission.md) · [Internal split](DB13c7a-go-bplus-internal-split.md)

Add the Go package `storage-bplus-write-propagation`.

```go
type Plan struct {
    RootID      int64
    Allocations int
    Images      []storagewalpreparecommit.PageImage
}

func Upsert(snapshot storagebpluscataloglookup.Snapshot, key, value []byte, available []int64) (Plan, error)
```

Validate the exact input snapshot and update key through path
admission. Preserve its error. Take the starting root ID from
the first ancestor, or the leaf ID for a leaf root. All plan
refusals return a zero Plan. Keep inputs stable during planning.

Apply the verified leaf upsert. If it fits, return the one
replacement image at the captured leaf ID. Preserve any error
other than the exact page-full refusal. On capacity overflow,
take one supplied allocation and use PlanUpsert to produce the
same-width left and right leaf pair and its separator. Keep
the old leaf ID for the left image and use the allocation for
the right. Both images precede any changed parents.

Process ancestors in reverse visit order while carrying a
separator and its right child. Use PlanInsert at each parent.
Return its exact error if refused. A fitting edit emits one
replacement at the original parent ID and stops propagation.
For a split, keep the original parent ID for the left image,
take the next allocation for the right image, and carry the
new separator and its right child upward. Emit each left
image before its right partner.

If a separator remains after the old root, check that one
more tree level stays within the traversal limit. Use
`ErrTreeDepth` for a refusal. Take the next allocation and
encode an internal root with the old root ID as leftmost and
the remaining separator and child on the right. Encode the
catalog with the new root ID. Preserve both codec errors.
Emit the fresh root image and then the catalog image.
Allocation order always follows split discovery from leaf to
root. Plan.Allocations is the count of IDs consumed.

An exhausted list returns `ErrAllocationNeeded` when a new
page is needed. Use `ErrAllocationID` for a nonportable
relative ID and `ErrAllocationAlias` if that ID names the
catalog, a page on the input path or an earlier allocation.
Check only IDs requested by the plan. The commit layer
checks the reservation bounds and zero bytes of those targets.

Verify exact images, allocation counts, and unchanged siblings
against an independent sorted-key and page model. Cross leaf
edits, a split absorbed by a parent, cascading internal splits,
root replacement and the depth ceiling. Check partial and
oversized allocation lists, aliasing, portable bounds, lower
codec errors, detached inputs, and a reachable leaf-link
scan after each split. Run both build lists, race, vet, guided
inputs and clean controls for omitting a changed parent or
publishing the catalog before its new root image.

## Local verification

The implementation is in `5f5f0026baf`. An independent
encoder matched 4,158 ordered page images across 63 full
cascades. It also checked a fitting edit, a split absorbed by
one parent, allocation order and the traversal depth ceiling.
A leaf split whose promoted key exceeds the internal root
capacity returns the exact codec error and a zero plan.

Both command lists passed at 95% statement coverage with race,
vet, tidy, 100,000 guided inputs, both clean mutation controls
and emulated Linux/386. The build graph added only this package
and its verified dependencies.
