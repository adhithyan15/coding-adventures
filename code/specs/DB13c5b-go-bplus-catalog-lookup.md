# DB13c5b — Look up a key through the persisted B+ root catalog

Read the catalog from its reserved data page and follow the
root it names. Restart callers use the same path as live readers.
[Root catalog](DB13c5-go-bplus-root-page.md) · [Point traversal](DB13b1-go-bplus-point-traversal.md)

Add the Go package `storage-bplus-catalog-lookup`.

```go
func Lookup(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID int64, key []byte) ([]byte, bool, error)
```

Open the existing pager and read the supplied relative catalog
ID. Preserve exact pager errors. Decode the complete root catalog
and preserve its first error. An uninitialized catalog returns
nil, false and nil. If its root ID equals the catalog ID, return
`ErrCatalogLink`.

For an initialized distinct root, delegate to the existing
B+ point traversal with the same device, data reservation and
key. Preserve its result and error. The call reads only the
catalog and chosen traversal. It performs no writes or flushes.
The caller supplies a stable device image during lookup.

Compare exact chosen reads and values after direct page writes,
memory restart and HDD restart. Check empty catalogs, aliased
roots, reserved offsets, malformed catalog bytes, invalid roots,
lower read errors and detached values. Run both build lists,
coverage, race, vet, guided inputs and clean mutation controls
for bypassing the persisted root and accepting a catalog self-link.

## Local verification

The implementation is in `928799cc17f`. The independent caller
matched 6,402 catalog routes, returned-value ownership checks,
and fault positions on the selected path. It checked the exact
catalog errors and the durable root after an unflushed catalog
change on sparse memory and HDD. Emulated Linux/386 passed.
Both command lists passed at 100% statement coverage with race,
vet, tidy, 100,000 guided inputs and both clean mutation controls.
