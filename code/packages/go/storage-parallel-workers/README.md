# storage-parallel-workers

`storage-parallel-workers` starts a bounded batch of Go callbacks behind one common gate. It creates exactly one goroutine per worker, waits until all goroutines are ready, checks cancellation, and then releases the batch together. All callbacks receive the original context and are allowed to finish even after a peer returns an error.

The returned `Report.Outcomes` preserves each exact error value in input order. `Execute` returns a `WorkerError` for the first non-nil outcome by input index, regardless of completion order, and joins every worker before returning. Callbacks cooperate with cancellation and synchronize any shared application state themselves.

```go
report, err := storageparallelworkers.Execute(ctx, workers)
```

This package is a bounded testing primitive. A later storage harness should provide explicit synchronization when composing callbacks with sequential devices.
