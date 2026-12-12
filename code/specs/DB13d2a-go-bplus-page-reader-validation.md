# DB13d2a — Validate a reachable B+ image through a page reader

Share the catalog and tree traversal between exact captured images and
sequential reads. The map API retains its whole-image membership check
and all its existing error identities and ordering.
[Captured image](DB13d1-go-bplus-image-validation.md)

Extend `storage-bplus-image-validation` with this operation.

```go
func ValidateReachable(catalogID int64, catalogImage []byte, read func(int64) ([]byte, error)) (Report, error)
```

Decode the catalog, validate its ID, and return the vacant report
without reading a page. For a nonvacant catalog, a nil reader returns
`ErrTreeReader`. Use the same depth, ID and alias checks as `Validate`
before issuing each child read. Read each reached noncatalog page once,
in the validator's left-to-right depth-first order. Propagate the first
reader error exactly. On success the image must pass the same width,
codec, routing, equal-depth and leaf-link checks as the map API.
Malformed ancestors stop descent and trailing links cannot trigger
a read. Refusals return the zero Report.

The reader provides stable bytes through the validation call. The caller
keeps the catalog bytes stable. Neither the shared traversal nor the
map adapter modifies returned data. The map adapter reports
`ErrTreeMissing` for an absent addressed page and `ErrUnreachablePage`
when any supplied page was not reached. The reader has no inventory of
its address space, so its report covers the selected tree's reachable
pages. Preserve map API precedence for vacant catalogs, missing pages,
leaf tails and unrelated supplied pages.

Replay the existing pure model through both entry points. Test the exact
reader call log, failure at each call, first malformed node, path depth
capacity, cycles, shared children, and the final leaf-link check. Check
zero report on all refusals and that no callback runs after the decisive
failure. Run both build lists, guided inputs, race, vet, and clean controls
for visiting an alias twice and masking a reader error.

## Local validation

Commit `e26d0c9f151` preserved the 41,160 independently encoded map
cases and matched 100 callback and structural decisions over a
seven-page tree. The model injected reader errors before, at and
beyond malformed pages and compared the exact read order and first
error. It also checked nil-reader admission and that a too-deep
child caused no read.

Both command lists reached 100% statement coverage on Linux. Race,
vet, tidy, Linux/386, and 100,000 guided inputs passed. Four clean
controls passed and all four mutations failed their named assertions.
The existing package graph and recipes remained byte-identical.
