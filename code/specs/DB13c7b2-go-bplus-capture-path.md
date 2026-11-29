# DB13c7b2 — Capture the selected persisted B+ path

Before planning an update, retain the path from the chosen
root through the reached leaf. A caller can use the child
ordinals to show exactly which pointer an update followed.
[Point traversal](DB13b1-go-bplus-point-traversal.md) · [Child ordinal](DB13c7b1-go-bplus-child-ordinal.md)

Extend the existing Go package `storage-bplus-point-traversal`.

```go
type Ancestor struct {
    PageID       int64
    Image        []byte
    ChildOrdinal int
}

type Path struct {
    Ancestors []Ancestor
    LeafID    int64
    Leaf      []byte
}

func CapturePath(device blockdevicecontract.Device, layout storagepagelayout.Layout, root int64, key []byte) (Path, error)
```

Reuse the Lookup traversal and its complete internal and
leaf validation. Preserve Lookup results and errors. Each
successful path contains the ancestors in physical visit
order followed by the leaf ID and bytes. A root that is
itself a valid leaf has nil Ancestors. All returned images
are detached and preserve the bytes read. Every failure
returns zero Path. CapturePath reads the same blocks in the
same order as Lookup and performs no writes or flushes. Keep
Lookup read-only and avoid retaining its ancestor images.
The caller maintains a stable device image for the call.

Check exact paths, child IDs and ordinals even when two
different ordinals point to the same page. Compare every
block refusal and malformed node with existing Lookup.
Preserve the depth check after a valid internal read at the
visit limit and before checking for a repeated child. The
same final visit may end at a valid leaf. Check out-of-range
child IDs, root zero, image ownership and empty leaf data.
Run both build lists, race, vet, guided inputs and clean
controlled failures for selecting the wrong ordinal and
returning a partial path on refusal.

The following catalog entry point captures catalog bytes
beside this path. It locates the root through the existing
catalog admission rule before traversal.

## Local verification

The implementation is in `65d6d7c2e4c`. The independent
caller matched 12,544 capture and fault decisions and all
6,400 earlier lookup decisions. Exact page images, detached
results and the depth ceiling passed. Both command lists
passed at 100% coverage with race, vet, tidy, guided inputs,
four clean controls and emulated Linux/386. The graph was unchanged.
