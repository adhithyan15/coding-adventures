# DB13e4b1 — Capture a reachable empty-leaf retirement plan

Use the persisted catalog to qualify the entire tree and the selected
leaf. Read the preceding sibling in the same parent before planning
retirement. The returned plan is ready for a later WAL transaction.
[Whole-tree inspection](DB13d2b-go-bplus-device-image-validation.md) · [Catalog lookup](DB13c5b-go-bplus-catalog-lookup.md) · [Empty right leaf](DB13e4a-go-bplus-empty-right-leaf-plan.md)

Add the Go package `storage-bplus-empty-right-leaf-capture`.

```go
func Plan(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID int64, key []byte) (storagebplusemptyrightleafplan.Result, error)
```

First validate the complete reachable tree through page I/O. Preserve
its exact error. Capture the catalog route to the supplied key and
preserve any capture refusal. A vacant catalog retains the capture's
vacancy error. A root leaf has no parent and returns `ErrRootLeaf`.
The selected leaf must have a preceding child in that parent. Use the
pure plan's `ErrRightOrdinal` when the selected ordinal is zero.

Use the final ancestor image as the parent and the selected leaf as
the right leaf. Decode the parent and resolve the preceding child ID
from its leftmost child or the previous separator. Open the data pager
and read that left sibling through its relative page ID. Preserve the
first lower refusal. Call the pure removal plan with these three owned
images and exact IDs. Return its two proposed changes and retired ID,
or its zero result on refusal. The operation only reads the device.

The caller maintains a single serialized interval and a stable tree
through both validation and capture. A later commit wrapper will keep
the same interval open through publication. That wrapper and the reuse
policy own lifecycle changes after the plan has been produced.

Check the exact ordered block trace, including all-tree validation
before the narrow capture, and compare the result with independent
encoded full images. Exercise a valid retirement, a root leaf, a leftmost
leaf, a nonempty selected leaf, global corruption outside the selected
route, and failures on the later sibling read. Test true restart,
detached outputs, both lists, race, vet, guided inputs and clean controls
for bypassing whole-tree admission and reading the wrong sibling.

## Local verification

Commit `6eb88dd3d87` matched the complete block trace for both the
middle and last leaf with 8-, 16- and 32-byte blocks. The independent
caller injected 756 errors and short reads across the whole-tree,
selected-path and preceding-sibling reads. It confirmed the exact
zero result and first error, checked detached outputs and reopened
durable memory after a volatile edit.

Both command lists reached 91.7% statement coverage. Race, vet, tidy,
independent emulated Linux/386, 100,000 guided inputs and both named
mutation controls passed. Graph discovery preserved 6,064 package
rows and 6,063 Linux recipes while adding 24 expected edges for the
new package.
