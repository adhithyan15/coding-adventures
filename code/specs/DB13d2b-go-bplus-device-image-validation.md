# DB13d2b — Validate the persisted B+ tree through page I/O

Inspect a stable tree reservation through the existing block and page
contracts. A caller can run the same inspection against a freshly reopened
durable image before trusting a recovered tree.
[Page reads](DB11b-go-page-io.md) · [Reachable validation](DB13d2a-go-bplus-page-reader-validation.md)

Add the Go package `storage-bplus-device-validation`.

```go
func Validate(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID int64) (storagebplusimagevalidation.Report, error)
```

Open the page reservation and preserve the typed pager error. Read the
catalog through its relative page ID, then pass its bytes and the pager's
page reader to the shared reachable validator. Every page read covers
its blocks in ascending order. Preserve a bad page ID, short returned
block, or injected read error from its origin. Subsequent reads stop at
the first structural or device refusal. Emit the zero report on refusal.
A vacant catalog reads only its own page. A successful report describes
the selected root and all reachable nodes, with no writes or flushes.

The caller supplies a stable sequential view of the device during the
whole operation. Inspect a new device after restart to assert properties
of the durable image. Read visibility for a live device follows its own
write-back policy. Other physical pages in the reservation may hold free,
reserved or unrelated data. Allocation ownership is a separate check.

Compare the exact block trace with a separate DFS model for layouts at
nonzero offsets, multiple blocks per page, root leaves, and multiple
internal levels. Inject read failures and malformed widths at every
requested block. Cross corruption, later I/O failure, nonzero padding,
branch aliasing and the 64-page depth cap. Run identical logical trees
through real memory and HDD-backed page reads where the tree fits.
Check that reopening after a cut observes the tree permitted by the
WAL recovery contract. Run both build lists, race, vet, the guided corpus,
and clean controls for misrouting the root or bypassing leaf validation.

## Local validation

Commit `add1e6211eb` matched 336 independently generated read failures
and malformed block widths across three physical geometries. The model
compared the exact visited block prefix and error identity. Native tests
covered true memory and HDD restart, including an HDD barrier that lost
its acknowledgement. An independent WAL caller also validated recovered
whole-tree structure in all 460 deeper-split cut histories.

Both build lists reached 100% statement coverage on Linux. Race, vet,
tidy, Linux/386, and 100,000 guided inputs passed. Both clean controls
passed and their exact mutations failed at the named assertions. The
build graph added only the validator and its 17 expected dependencies.
