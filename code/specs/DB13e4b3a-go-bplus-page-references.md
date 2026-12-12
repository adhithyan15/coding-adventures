# DB13e4b3a — Check one page against live B+ references

Classify a relative data page against the complete persisted B+
tree. An allocator can later combine this information with durable
ownership and checkpoint evidence before reusing a retired page.
[Device image validation](DB13d2b-go-bplus-device-image-validation.md) · [Retirement transaction](DB13e4b2-go-bplus-empty-leaf-retirement-transaction.md)

Add the Go package `storage-bplus-page-references`.

```go
type Report struct {
    CatalogPresent bool
    Protected      bool
}

func Inspect(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID, candidateID int64) (Report, error)
```

Open the data pager, validate that the candidate lies within the
reservation, and read the catalog in that order. Preserve the exact
lower errors. Validate the catalog and all reachable tree pages
through the existing image validator and the same data pager.
Observe the relative IDs read by that validator. Preserve the
complete tree refusal even when a preceding read matched the
candidate. All refusals return the zero report.

A valid result has `CatalogPresent` set when the catalog names a
root. `Protected` is true for the catalog itself and every page in
the validated tree. A vacant catalog still protects its own page.
Exercise relative ID zero in both positions. Read only the catalog
and the pages demanded by the tree walk. An unreachable candidate
can retain its previous bytes, including malformed stale bytes.

The caller supplies one stable serialized device view. The result
describes references reachable in that view. Reuse requires durable
allocator ownership, WAL and checkpoint admission and the absence
of protected reader lifetimes. It is a separate operation.

Check exact read order, all lower refusals, corrupt leaves after a
matching candidate, complete owned links, vacancy, root alias and
one reserved but unreachable page. Check a retirement by inspecting
the same ID before publication and after actual durable restart.
Run both build lists, race, vet, guided inputs, 386 and clean
controls for stopping on the first match or attempting to inspect
the raw bytes of an unreachable candidate.

## Local verification

Commit `3c312479e1f` matched all 128 candidate IDs at each of three
block widths and 840 physical read and width errors. Both the
independent memory-backed case and the retained timed HDD case
restarted after real retirement. The removed page lost its live
reference while its raw bytes remained intact.

Both lists reached 100% statement coverage. Race, vet, tidy,
emulated Linux/386, Windows/amd64 compilation, 100,000 guided
inputs and both named controls passed. Discovery preserved 6,068
package rows and 6,067 Linux recipes, adding 42 expected edges.

The stable reader entry point admits the catalog and each reached page
through the data reservation before requesting its bytes. The catalog must
match the layout width, and the complete walk checks every reached page
at that width. A read or layout refusal preserves the exact lower error
and returns an empty report.
