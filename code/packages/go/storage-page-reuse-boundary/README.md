# Storage page reuse boundary

This package admits the durability boundary between a page's retirement and
later physical clearing. It asks the page-lifecycle reducer to make the exact
retired generation reusable, validates the checkpoint record through its codec,
then requires a Ready checkpoint beyond the retirement epoch. If the Ready
checkpoint is the immediately following epoch, its `PreviousLSN` must include
the retirement commit rank.

Every refusal returns the zero lifecycle state and preserves the lower
lifecycle or checkpoint error. A successful result has the same generation in
`Reusable` phase with retirement epoch and rank cleared. This pure operation
does not clear storage or establish live-tree, current-WAL, reader-lifetime, or
ownership fences.

```go
next, err := storagepagereuseboundary.Prepare(retired, retired.Generation, checkpoint)
```

Run the native checks in `BUILD` or `BUILD_windows` from this directory.
