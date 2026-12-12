# DB13a3 — Search one B+ tree page by its ordered keys

Use the exact persisted page formats for an individual route or
leaf lookup. These decisions will be the steps in tree traversal
after the root and its reservation are established.
[Leaf pages](DB13a1-go-bplus-leaf-page.md) · [Internal pages](DB13a2-go-bplus-internal-page.md)

Add the pure Go package `storage-bplus-page-search`.

```go
func Route(internalPage, key []byte) (childPage int64, err error)
func Find(leafPage, key []byte) (value []byte, present bool, err error)
```

Decode the entire supplied page through the corresponding codec
before searching. Preserve its exact error, including malformed
slots past the search point. Refused routes return zero. Refused
finds return nil and false.

Use unsigned lexicographic byte order. A route selects the right
child of the greatest separator at or below the requested key.
If no separator meets that condition, return the leftmost child.
A key equal to a separator therefore enters that separator's
right subtree. A valid zero page ID is an ordinary result.

A find uses the same ordering and succeeds only on an exact key
match. A miss returns nil, false and nil. An empty stored value
returns nil, true and nil. A hit owns its result bytes. Empty
query keys are valid. Both operations leave their input buffers
unchanged. Use binary search on the decoded ordered sequence.

Compare both operations with independent linear selection over
finite ordered sets, query keys that are exact or proper prefixes
and the first and last possible ranges. Verify full-page typed
refusals, detached values and empty-key and empty-value behavior.
Run both build lists, coverage, race, vet, guided inputs and clean
mutation controls for routing equality left and treating the next
larger leaf key as a hit.

## Local verification

The implementation is in `9331da0be81`. An independent linear
oracle matched 36,864 route and lookup decisions on 1,024
persisted leaf and internal page pairs. It checked separator
equality, empty stored values, proper prefixes, later malformed
slots and detached lookup results. Race and vet passed.

Both command lists passed at 100% statement coverage with race,
vet and tidy. The package passed 100,000 guided inputs and both
clean mutation controls. Build discovery gained only this
package and its six expected edges.
