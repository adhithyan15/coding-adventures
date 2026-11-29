# DB13c6a — Plan initial B+ root writes and the first root split

Prepare full data-page images for a fresh B+ tree or an edit to
its single root leaf. A later caller can commit those images
together through the verified WAL transaction path.
[Root catalog](DB13c5-go-bplus-root-page.md) · [Leaf edit plan](DB13c4-go-bplus-leaf-upsert-plan.md) · [WAL transaction](DB12c2c3c-go-wal-commit.md)

Add the pure Go package `storage-bplus-root-write-plan`.

```go
type Destinations struct {
    Catalog   int64
    RightLeaf int64
    NewRoot   int64
}

type Plan struct {
    RootID int64
    Images []storagewalpreparecommit.PageImage
}

func Seed(width, catalogID, rootID int64) (Plan, error)
func Upsert(catalogPage, rootPage, key, value []byte, destinations Destinations) (Plan, error)
```

Seed validates the catalog and root IDs in that order. Valid IDs
range from zero through 9,007,199,254,740,990. Use `ErrPageID`
for an invalid ID and `ErrPageAlias` when they match. Encode an
empty terminal leaf at the requested width, then its catalog.
Preserve lower errors. Return the leaf image followed by the
catalog image, with the supplied root ID.

Upsert decodes the catalog first and preserves its error. Use
`ErrRootMissing` for a vacant catalog. Validate its destination
ID with `ErrPageID` and reject aliasing the current root. Require
equal image widths with `ErrImageWidth`. Decode the root using
the leaf codec and preserve its error. A root leaf must have
no next link, using `ErrRootIsLinked` when it has one.

Run PlanUpsert with the original root image and requested right
leaf. Preserve its errors. A fitting edit returns one image at
the observed root ID. The right and new root destinations are
unused on this path.

After a split, validate the new root ID and require all four
physical IDs to be distinct. The split planner already validates
the right leaf ID. Encode the new internal root with the old
root as its leftmost child, and the promoted key and new right
leaf as its only separator pair. Encode the catalog with the
new root ID at the same width. Preserve either encoding error.
Return images in left leaf, right leaf, internal root, catalog
order, with the new root ID.

Successful images are owned. Refusal returns a zero Plan.
The outer caller owns reservation membership, free-page
admission, unchanged source bytes during planning and atomic
publication. This package issues no device calls.

Check exact image sequences and bytes, narrow parent overflow,
portable IDs, aliases, old-catalog precedence, root link
validation and detached output. Run both build lists, coverage,
race, vet, guided inputs and clean mutation controls for leaving
the catalog on the old root and accepting a page alias.

## Local verification

The implementation is in `ee8c506e36b`. The independent byte
and map model matched 7,800 ordered plans, including 2,834
four-image splits, and 18 fresh-root plans. Both command lists
passed at 94% statement coverage with race, vet, tidy,
100,000 guided inputs and both clean mutation controls.
Build discovery added only the root planner and its dependencies.
