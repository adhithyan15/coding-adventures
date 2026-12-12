# DB13c2 — Plan a byte-balanced B+ leaf split

Convert one ordered list that exceeds a leaf's capacity into
two canonical leaf pages. The first key on the right becomes
the separator inserted into the parent.
[Leaf page format](DB13a1-go-bplus-leaf-page.md) · [Single-leaf edits](DB13c1-go-bplus-leaf-upsert.md)

Add the pure Go package `storage-bplus-leaf-split`.

```go
type Result struct {
    Left      []byte
    Right     []byte
    Separator []byte
}

func Split(width int64, leaf storagebplusleafpage.Leaf, rightPage int64) (Result, error)
```

Check the width and original next link using the admitted leaf
bounds and their exact errors. The new right page must be a
valid portable page ID from zero through 9,007,199,254,740,990.
If it equals the original next page or lies outside that
range, return `ErrSplitLink`. The caller reserves this page ID
separately from the existing leaf. Check strict key order
before fit decisions and preserve the leaf codec's key-order
error.

Each page uses 36 fixed bytes. Each live entry requires another
12 fixed bytes plus its key and value lengths. If the full list
fits one page, return `ErrSplitUnneeded`. Otherwise consider
each boundary that leaves at least one entry on both sides.
Among boundaries where both pages fit, minimize the absolute
difference in used bytes. Break ties by choosing fewer entries
on the left. Use bounded arithmetic. If no boundary fits, use
`ErrNoLeafSplit`. Determine the boundary before encoding pages.

The left page points to the new right page. The right page
retains the original next link. Encode both at the requested
width and preserve lower errors. Return detached page images
and a detached copy of the first key on the right. Refusal
returns zero Result. Input entry contents stay caller-owned.

Compare each split point with exhaustive byte-capacity choices
over small records and with independently ranked boundary
decisions over wider pages. Include empty values, prefix keys,
ties, exact fills, oversized entries, detached output, and
correct next links. Run both build lists, coverage, race, vet,
guided inputs and clean mutation controls for choosing the
wrong tied boundary and promoting the last left key.

## Local verification

The implementation is in `ab7ce7c480a`. An independent exhaustive
boundary search matched 20,736 decisions and 2,091 byte-exact
splits. It checked both pages at maximum width, one extra byte,
refusal order and detached output. Race, vet and emulated
Linux/386 passed.

Both command lists passed at 96.7% coverage with race, vet and tidy.
The package passed 100,000 guided inputs and both clean mutation
controls. Build discovery added only this package and five edges.
