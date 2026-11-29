# DB14c1 — Execute an admitted schedule with Go workers

Use one goroutine for each modeled worker. Dispatch the admitted
observations in their recorded order so a concurrency test can
reproduce the same worker turns.
[Schedule replay](DB14b-go-deterministic-schedule-replay.md)

Add the Go package `storage-scheduled-workers`.

```go
type Worker func(context.Context, storageschedulereplay.Observation) error

type Report struct {
    Model        storageschedulereplay.Result
    Acknowledged int
}

type WorkerError struct {
    Index int
    Cause error
}

func Execute(ctx context.Context, start storageschedulestate.State, commands []storageschedulestate.Command, workers []Worker) (Report, error)
```

Require a context, with `ErrContext` for nil. Replay the complete
model before starting any worker. Preserve its exact error and
reported model result without dispatching turns. Validate one nonnil
worker for each task ID in ascending order. Refuse a different or
incomplete set with `ErrWorkers` before dispatch. Check the context
before the first dispatch. A trace with zero observations returns
without starting worker goroutines.

Dispatch each observation to the goroutine for its actor. Wait for its
callback to return before dispatching the next observation. Count one
acknowledgement after a nil callback result. On a callback error return
a `WorkerError` with the zero-based observation index and exact cause.
Implement `Unwrap` to preserve the cause. Preserve the acknowledged
prefix and full admitted model report. Later callbacks have no effects.

Check context cancellation before each dispatch and return its exact
error with the completed prefix. If cancellation reaches a dispatched
callback, allow that callback to return and preserve its reported result.
Callbacks cooperate with cancellation and return. Close and join every
worker before returning. The caller keeps the worker and command slices
stable for the call.

Verify worker identity, exact order and observations, preflight no effects,
failed callbacks, cancellation before dispatch and during a callback,
and termination of every worker after failure. Run both lists, native
race checks, vet, tidy, 386, seeded replay histories, guided inputs for
admission and named controls for dispatching to the wrong worker or
continuing after a callback fails. A later stress harness drives multiple
workers concurrently through the storage engine's actual entry points.
