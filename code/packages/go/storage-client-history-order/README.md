# storage-client-history-order

`storage-client-history-order` converts complete begin/end observations from
concurrent clients into the partial order a sequential replay must respect.
Each returned `uint64` mask is indexed by the original input order and marks
every operation whose end rank precedes that operation's begin rank.

Overlapping intervals create no ordering edge. The input order is not a claim
about execution order, and sparse rank values are valid. `Predecessors` checks
the bounded event history before constructing any masks; refusals carry the
zero-based interval index and unwrap to the exact validation cause.

```go
masks, err := storageclienthistoryorder.Predecessors(intervals)
if err != nil {
	return err
}
// A ready operation i has no predecessor bit still pending in the replay.
```
