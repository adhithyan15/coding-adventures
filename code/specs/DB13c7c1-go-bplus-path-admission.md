# DB13c7c1 — Admit a captured B+ update path

Check that the images supplied to the pure tree planner
describe one consistent route. Each selected parent pointer
must name the next captured page. Every key in the reached
leaf must lie inside the intersection of the selected ranges.
[Catalog capture](DB13c7b3-go-bplus-catalog-path.md) · [Child ordinals](DB13c7b1-go-bplus-child-ordinal.md)

Add the Go package `storage-bplus-path-admission`.

```go
func Validate(snapshot storagebpluscataloglookup.Snapshot, key []byte) error
```

First decode the exact catalog image and preserve its refusal.
A vacant catalog returns `ErrVacantCatalog`. Require one through
the documented traversal limit of captured tree pages, including
the leaf. An excessive path returns `ErrPathDepth`.

Next require portable relative page IDs for the catalog and tree
pages. Use `ErrPathPageID` for a refusal. The IDs must be pairwise
distinct. Use `ErrPathAlias` for a repeat. Apply these checks in
catalog and visit order. Require the catalog's persisted root to
equal the first captured tree ID, using `ErrPathRoot` otherwise.

Take the fixed width from the catalog. In visit order, require
each captured image at that width, using `ErrPathWidth`.
Decode an ancestor as an internal page and preserve its error.
Its ordinal must name an existing child position and its exact
pointer must match the next captured page ID. An invalid ordinal
returns `ErrPathOrdinal` and a wrong pointer returns `ErrPathLink`.

For each selected ordinal, the previous separator is the
inclusive lower bound if one exists. The next separator is the
exclusive upper bound if one exists. Require the update key
inside the selected interval using `ErrPathRange`. Intersect
those intervals using unsigned lexicographic comparison. Decode
the reached leaf with the admitted leaf codec and preserve its
refusal. Require every leaf entry key inside the intersection
using `ErrPathRange`. Empty boundaries are ordinary keys.
An absent boundary is unbounded. The caller keeps all bytes
stable during validation and any immediate use of the result.

Compare each exact ordinal and pointer with the route oracle
and intersect scopes independently for finite depth and key
sets. Cross malformed catalog and node images, repeated IDs,
mismatched widths, invalid ordinals, incorrect selected child
pointers, keys on each endpoint and the traversal limit.
Check no input mutation, both build lists, race, vet, guided
inputs and clean controls for source-pointer mismatch and a
leaf record outside its admitted range. A later whole-tree
validator checks siblings and leaf-link consistency.

## Local verification

The implementation is in `2ae60959064`. An independent child
rank model matched 69,904 update and leaf-entry combinations,
including 513 admitted paths. Ten additional cases checked
exact refusal precedence. Both command lists passed at 100%
coverage with race, vet, tidy, 100,000 guided inputs, both
clean mutation controls and emulated Linux/386.
