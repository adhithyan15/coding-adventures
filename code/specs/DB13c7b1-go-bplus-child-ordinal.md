# DB13c7b1 — Identify an internal child by its routing ordinal

A writable B+ path needs the input pointer that led to each
child. Store the ordinal along with the relative page ID.
[Internal format](DB13a2-go-bplus-internal-page.md) · [Page search](DB13a3-go-bplus-page-search.md)

Extend the existing Go package `storage-bplus-page-search`.

```go
type Child struct {
    Ordinal int
    PageID  int64
}

func RouteChild(internalPage, key []byte) (Child, error)
```

Use the existing full internal-page decoder and preserve its
first error. A refusal returns zero Child. With N separators,
ordinals run from zero through N. Zero names the leftmost
child. Ordinal i greater than zero names the right child of
separator i−1. Choose the count of separators less than or
equal to the key in unsigned lexicographic order. Equality
takes the corresponding right child. `Route` keeps its existing
API and uses the same decision. Page IDs can repeat in an
encoded page, so derive the ordinal from key order and keep
the selected identity even for equal child IDs.

Use the existing full malformed-page and bounded routing
tests. Add an independent direct ordinal count with empty
keys, equal keys, multi-byte prefix keys, repeated child IDs
and the first and last intervals. Check lower error identity
from malformed records beyond the chosen ordinal, exact
compatibility with Route, both build lists, race, vet, guided
inputs and a clean mutation control for equality routing.

## Local verification

The implementation is in `fa2ee91c588`. Independent checks
matched 34,816 ordinals, including 11,264 equal-separator
decisions and 12,226 nonzero ordinals that share the first
child's page ID. All 36,864 previous route and find decisions
still passed. Both command lists passed at 100% coverage with
race, vet, tidy, 100,000 guided inputs and both clean mutation
controls. Emulated Linux/386 passed. Build discovery was unchanged.
