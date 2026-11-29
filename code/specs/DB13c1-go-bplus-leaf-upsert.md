# DB13c1 — Insert or replace one record in a B+ leaf

Edit a leaf while preserving its key order and next-page link.
When the resulting records exceed the page's capacity, a later
split operation can take over.
[Leaf page format](DB13a1-go-bplus-leaf-page.md) · [Single-page search](DB13a3-go-bplus-page-search.md)

Add the pure Go package `storage-bplus-leaf-upsert`.

```go
func Upsert(page, key, value []byte) ([]byte, error)
```

Decode the complete leaf first and preserve its typed error.
Use unsigned lexicographic key order. If an exact key exists,
replace its value while preserving the key bytes, entry count
and ordinal. Otherwise insert the new record at its sorted
ordinal. Empty keys and values are valid. Preserve the next
page ID and original width.

Encode through the admitted leaf codec and preserve any
capacity refusal. An accepted change returns a detached page.
A refusal returns nil. The successful page and subsequent
decoded records are independent of every input slice. Both
operations leave the input page unchanged.

Compare against an independent ordered map and exact byte
model across replacement, insertion at each boundary,
proper-prefix keys, empty values, exact fits and overflow.
Check inherited malformed-page errors and ownership over
mixed sequences. Run both build lists, coverage, race, vet,
guided inputs and clean mutation controls for inserting a
duplicate and dropping the persisted next link.

## Local verification

The implementation is in `bf15e437ad6`. A separate ordered-map and
byte model matched 37,260 updates across five page widths and
three next links. It matched 23,877 exact admitted page images,
capacity refusals, malformed-source precedence and detached input.
Race and vet passed.

Both command lists passed at 100% statement coverage with race,
vet and tidy. The package passed 100,000 guided inputs and both
clean mutation controls. Build discovery gained only the leaf
upsert package and its five expected edges.
