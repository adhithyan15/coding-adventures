# DB13c7b3 — Capture a writable B+ path from the root catalog

Capture the catalog and the visited tree pages during one
sequential interval. Bottom-up planning can then use the
relative page IDs, selected child ordinals, and original bytes.
[Catalog lookup](DB13c5b-go-bplus-catalog-lookup.md) · [Path capture](DB13c7b2-go-bplus-capture-path.md)

Extend the existing Go package `storage-bplus-catalog-lookup`.

```go
type Snapshot struct {
    CatalogID    int64
    CatalogImage []byte
    Path         storagebpluspointtraversal.Path
}

func CapturePath(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID int64, key []byte) (Snapshot, error)
```

Share the catalog read, decode and self-link checks with Lookup.
Call the existing path capture for the admitted root. Return
the supplied catalog ID, its exact captured bytes and the
detached path. A vacant catalog returns `ErrVacantCatalog`.
Preserve every lower error, including `ErrCatalogLink`, and
return a zero Snapshot on any refusal. Lookup preserves its
existing result for vacancy, exact read order and validation.
Both entry points require a stable device image during the call.

Check exact bytes and path for a leaf root, an internal root, and
a multi-level tree. Exercise a catalog at a nonzero offset and a
root at relative page zero. Compare exact lower read interruptions
and refusal effects with Lookup. Exercise an actual restart before
capturing and mutate returned image bytes to check detachment.
Run both build lists, race, vet, guided inputs and clean controls
for using the catalog ID as the root and returning a partial capture.

## Local verification

The implementation is in `30e3f4ec84e`. The independent
caller matched 6,400 capture and fault decisions and all
6,402 earlier catalog lookup decisions. It checked the actual
memory and HDD opening paths and detached images. Both command
lists passed at 100% coverage with race, vet, tidy, 100,000
guided inputs, three clean controls and emulated Linux/386.
The graph and recipes matched the earlier lookup package.
