# DB13e1 — Delete an exact key from a canonical B+ leaf

Remove one key/value entry from an immutable leaf image. Preserve
its successor address and every surviving entry. The callers that
own parent pages and page reuse apply their own occupancy policy.
[Leaf format](DB13a1-go-bplus-leaf-page.md) · [Leaf upsert](DB13c1-go-bplus-leaf-upsert.md)

Add the Go package `storage-bplus-leaf-delete`.

```go
type Result struct {
    Removed bool
    Image   []byte
}

func Delete(page, key []byte) (Result, error)
```

Decode the complete canonical input page first. Preserve the lower
leaf codec's exact error and return a zero result on refusal. Search
by the codec's unsigned lexicographic byte order. A nil and empty key
name the same key. An absent key returns the zero result with no error.
An arbitrarily wide absent key is an ordinary lookup miss.

On a match, omit exactly that entry and encode the remaining entries
at the original width with their original successor. Return the
owned canonical image and set `Removed`. An empty resulting leaf is
valid at this layer. The input page and key remain unchanged on every
path. Decode before deciding absence, including empty leaves and keys
outside the surviving range. Propagate any encode refusal with a zero
result.

Compare against an independently serialized ordered vector. Cover
first, middle, last and only entries, misses at every insertion rank,
empty and non-ASCII keys, empty values, exact-fit and padded widths,
and all pointer endpoints. Check input aliasing, detached output,
canonical zero gap bytes, exact codec errors and repeat deletion.
Run both build lists, guided inputs, race, vet, and clean controls
for removing a neighboring entry and changing the successor link.

## Local validation

Commit `b5603d0868b` matched 18,424 independently encoded decisions,
including 4,712 exact resulting leaf images and absence on repeated
removal. The checks crossed six widths, four successor values, and
an aliased key. Codec refusals preceded the decision to return a miss.

Both build lists reached 92.9% statement coverage on Linux. The
remaining branch forwards a defensive encode error. Removing an
entry from a validated image cannot increase page occupancy. Race,
vet, tidy, 386, 100,000 guided executions and both named mutation
controls passed. The graph gained five expected dependency edges.
