# B+ page reuse

This package executes the admitted reuse plan while the caller holds a
serialized device and allocator view. It clears the retired page, requires the
clear barrier to acknowledge, publishes the planned ownership-cell transaction
through the WAL, and reports reusable ownership only after WAL replay and its
barrier acknowledge. Partial writes and later failures retain their receipts;
the allocator must continue treating the page as retired until recovery proves
the ownership transaction.

The caller must ensure no earlier reader can still access the retired page.
This package performs no concurrent reader-lifetime coordination.

```go
result, err := storagebpluspagereuse.Reuse(device, log, data, checkpoint, request)
```

Run the package checks with the three commands in `BUILD` or `BUILD_windows`.
