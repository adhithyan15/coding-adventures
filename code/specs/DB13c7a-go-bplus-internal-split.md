# DB13c7a — Plan a B+ internal insertion and split

When a child splits, its parent receives a separator. If the
parent fills, promote one of its separators and preserve the
same routes through two internal pages.
[Internal insertion](DB13c3-go-bplus-internal-insert.md) · [Leaf split](DB13c2-go-bplus-leaf-split.md)

Extend the existing Go package `storage-bplus-internal-insert`.

```go
type Plan struct {
    Left      []byte
    Right     []byte
    Separator []byte
}

func PlanInsert(page, separator []byte, rightPage int64) (Plan, error)
```

Share the decoded ordered insertion with `Insert`. Preserve
all of `Insert`'s behavior, including duplicate precedence and
encoder errors. PlanInsert first tries that same encoding.
On success return it as Left and leave Right and Separator
nil. Only `storageslottedpage.ErrPageFull` starts split planning.
Every refusal returns zero Plan. On that overflow path, first
require a portable right child ID and preserve `ErrChildPage`
on refusal.

For each candidate separator ordinal, let its key be the
promoted key and exclude it from both child pages. The left
page has the original leftmost child and all earlier
separators. The right page starts with the promoted key's
associated right child and keeps all later separators. Both
receive the source width. A side can have one child with no
separators, as required by small page widths. A split is
feasible when both encoded sides fit and the promoted key
would fit as the only separator on a page of this width.
This keeps the result admissible for the next parent.

The encoded demand for one side is 36 bytes plus 20 bytes
and key length per retained separator. Choose the feasible
candidate minimizing the absolute difference between the
two demands. Ties use the smallest ordinal. Return
`ErrNoInternalSplit` if no candidate fits. The right image
distinguishes a split with an empty promoted key from a
fitting insertion. The caller retains ownership of inputs
and receives detached images and key bytes.

Use bounded arithmetic with the source width at most 65,536.
Compute candidate demands in linear time after the ordered
insertion. Use the admitted codec for final images and
preserve its exact errors. This layer has no device calls
and leaves new internal page IDs and WAL publication to the
tree planner.

Compare every feasible promotion on finite ordered key sets
with varied widths and byte lengths. Check all exact canonical
pages and child routes at, before and after each separator.
Check invalid children on overflow, duplicates, zero-length
keys, unary sides, no feasible split, tie order, caller-owned
output, and the existing Insert tests. Run both build lists,
coverage, race, vet, guided inputs and clean controlled failures
for retaining the promoted key and using the wrong right
leftmost child.

## Local verification

The implementation is in `bf706b7da35`. An independent encoder
compared 33,192 split plans, including 7,770 actual splits and
336 ties, and checked 276,336 child routes. All earlier 31,860
insertion decisions still passed. Both command lists passed at
95.5% statement coverage with race, vet and tidy. Two guided
100,000-input campaigns, four clean mutation controls and
emulated Linux/386 passed. The build graph and recipes were
byte-identical to the earlier insertion package.
