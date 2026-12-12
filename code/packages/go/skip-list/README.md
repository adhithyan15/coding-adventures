# skip-list

`skip-list` is a generic ordered index with probabilistic forward links. The
caller supplies a strict weak ordering. `Insert`, `Delete`, and lookup methods
use comparator equality, so equal values replace the stored value without
creating a duplicate node.

`FirstGreaterOrEqual(probe)` seeks from the highest populated level and returns
the first stored value for which `less(value, probe)` is false. It returns the
zero value and `false` for a nil receiver or when there is no successor. The
seek borrows values and performs no heap allocation when its comparator does
not allocate.

```go
index := skiplist.New(func(a, b string) bool { return a < b })
index.Insert("maple")
index.Insert("willow")

next, ok := index.FirstGreaterOrEqual("oak") // "willow", true
```

The comparator must remain stable for values while they are stored. Mutations
and concurrent access must be serialized by the caller. `Clone` copies the
index structure; reference-typed values keep their ordinary Go sharing
semantics.

Run `sh BUILD` for unit/property tests and coverage. Run `go test -race ./...`
and `go vet ./...` for the additional race and static-analysis checks.
