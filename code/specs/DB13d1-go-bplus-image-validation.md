# DB13d1 — Validate a complete captured B+ image

Walk from the persisted catalog root in child order. Check
that every tree page has one owner, all leaves have the same
depth, and each leaf's next pointer names its in-order neighbor.
[Catalog format](DB13c5-go-bplus-root-page.md) · [Update path admission](DB13c7c1-go-bplus-path-admission.md) · [Leaf-chain scan](DB13b2-go-bplus-leaf-chain-scan.md)

Add the Go package `storage-bplus-image-validation`.

```go
type Report struct {
    RootID int64
    Height int
    Pages  int
    Leaves int
}

func Validate(catalogID int64, catalogImage []byte, pages map[int64][]byte) (Report, error)
```

The map contains the captured pages of one tree and excludes
its catalog. Read only these inputs and keep them unchanged.
The caller supplies a stable capture. Every refusal returns
zero Report.

Decode the catalog first and preserve its error. Check its
portable relative ID and return `ErrTreePageID` for a nonportable
ID. A vacant catalog succeeds with zero Report when the map is empty. Use `ErrUnreachablePage` for
entries that are outside the selected tree.

Visit the root at height one and traverse each internal node's
children left to right. Admit the portable relative page ID.
A page already visited or equal to the catalog returns
`ErrTreeAlias`. An absent page returns `ErrTreeMissing`.
Require every visited image to have the catalog width with
`ErrTreeWidth`. Check the 64-page path limit before reading
a deeper child with `ErrTreeDepth`. Use the existing slotted,
internal and leaf codecs and preserve their exact errors.
Use the existing traversal node-kind refusal for an invalid type.

The root range is unbounded. For each internal node, keep its
separators inside the inherited range. A child inherits that
range intersected with the interval from its adjacent
separators. The lower bound is inclusive and the upper bound
exclusive. Require every leaf key inside its inherited range.
A key outside that range returns `ErrTreeRange`.

Each reached leaf must have the same height as the first.
Use `ErrUnequalLeafDepth` for a mismatch. The previous leaf's
next pointer must name the current leaf and the final leaf
must carry NoNextPage. An incorrect link returns
`ErrTreeLeafLink`. Before success require that all supplied
pages were visited. Populate RootID, leaf height and counts
only after the validation succeeds.

Compare small complete trees with a separate ordered model.
Cross a leaf root, unary internal pages, nonzero catalog
offsets, duplicate pointers, wrong types, cycles, missing
pages, boundary keys, uneven leaf depth and incorrect links.
Check deterministic refusal order, no mutation, both build
lists, race, vet, guided inputs and clean controls for a shared
child and a broken leaf link. The following layer captures
pages from the actual device and preserves its I/O errors.

## Local validation

Commit `7071d2b129a` matched 41,160 independent range and leaf-link
checks over manually encoded three-leaf trees, including empty keys,
empty leaves and mixed corruptions. Nested boundaries, a 64-page path,
a depth refusal before revisiting the catalog, and immutable inputs
passed separately. The exact report preserves lower codec errors.

Both build lists reached 100% statement coverage on Linux. Race, vet,
tidy, Linux/386, and 100,000 guided inputs passed. The clean controls
passed and mutations of alias checking and the leaf link each failed at
their named assertion. The build graph gained 12 expected edges for
this package and preserved every prior row and recipe.
