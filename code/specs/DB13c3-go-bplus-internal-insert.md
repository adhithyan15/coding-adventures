# DB13c3 — Insert a promoted separator into a B+ internal page

Add one promoted key and its right child to a parent page.
The existing leftmost child and other separators keep their
relative order.
[Internal format](DB13a2-go-bplus-internal-page.md) · [Leaf split](DB13c2-go-bplus-leaf-split.md)

Add the pure Go package `storage-bplus-internal-insert`.

```go
func Insert(page, separator []byte, rightPage int64) ([]byte, error)
```

Decode the whole source page first and preserve its typed error.
Find the insertion ordinal under unsigned lexicographic key order.
Use `ErrDuplicateSeparator` for an equal existing key. Otherwise
insert the key with its right child at that ordinal.

Encode with the admitted internal codec at the original page width.
Preserve its exact errors, including capacity and invalid child IDs.
A success returns detached bytes. A refusal returns nil. The inputs
remain caller-owned and unchanged. The outer tree update owns
child identity across nodes and its transactional publication.

Compare exact page bytes and ordered routes before and after
mixed insert histories. Include a key below every separator,
after all separators, an empty key, duplicate precedence, both
portable child boundaries, capacity, and detached bytes. Run both
build lists, coverage, race, vet, guided inputs and clean mutation
controls for accepting a duplicate and replacing the leftmost child.

## Local verification

The implementation is in `aee27f70212`. An independent ordered-map
model matched 31,860 insertion decisions and 17,757 exact pages. It
preserved the leftmost child, checked source and duplicate refusal
order, and verified detached results. Race and vet passed.

Both command lists passed at 100% coverage with race, vet and tidy.
The package passed 100,000 guided inputs and both clean mutation
controls. Build discovery added only this package and five edges.
