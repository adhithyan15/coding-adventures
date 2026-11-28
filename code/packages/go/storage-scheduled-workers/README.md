# storage-scheduled-workers

`storage-scheduled-workers` executes a schedule admitted by `storage-schedule-replay`. It creates one goroutine for each task ID and delivers the replay observations to the corresponding worker in order, waiting for each callback before dispatching the next.

The entire command model and worker set are validated before any callback runs. The returned report retains the full model trace and counts successful callbacks. A callback refusal returns a `WorkerError` with the zero-based observation index and exact cause; cancellation before a dispatch preserves the acknowledged prefix. Callback implementations should cooperate with the supplied context and return, allowing the executor to close and join every worker before it returns.

```go
report, err := storagescheduledworkers.Execute(ctx, start, commands, workers)
```

This package controls deterministic test workers. It is not a production scheduler and does not dispatch observations concurrently.
