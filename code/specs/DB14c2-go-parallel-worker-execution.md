# DB14c2 — Run Go workers concurrently

Start a bounded batch of workers together and retain the result of each
callback. The batch gives storage stress tests a common start gate and a
stable receipt even when callback completion order changes.
[Scheduled worker replay](DB14c1-go-scheduled-worker-execution.md)

Add the Go package `storage-parallel-workers`.

```go
type Worker func(context.Context) error

type Report struct {
    Outcomes []error
}

type WorkerError struct {
    Index int
    Cause error
}

func Execute(ctx context.Context, workers []Worker) (Report, error)
```

Validate the context first. A nil context, including a typed nil, returns
`ErrContext`. Then require between one and
`storageschedulestate.MaxTasks` callbacks with no nil entries. An invalid
batch returns `ErrWorkers`. Finally return the exact error from an already
canceled context. Each refusal returns the zero report before worker launch.

Create one goroutine for each callback. Wait until every goroutine reaches
the common start gate, then check the context again. If canceled, release
the waiting goroutines without invoking callbacks, join them and return the
zero report and exact context error.

Once the gate opens for work, invoke each callback once with the original
context. Each callback cooperates with cancellation and returns. The caller
keeps the input slice stable and synchronizes any state shared by callbacks.
A failing worker leaves other workers free to finish. Join all workers
before returning and include their exact error values, including nil,
in the original input order. Return a `WorkerError` for the first
non-nil error by zero-based input index and expose its cause with
`Unwrap`. The batch succeeds if every callback returns nil, even if the
context was canceled after the gate opened.

Use channel-based tests to require overlapping callback lifetimes, drive
cancellation at the gate and observe all workers exit after peer failure.
Exercise shared synchronized state, concurrent Execute calls, boundary
counts, and varied completion and error order. Run both build lists, race,
vet, tidy, 386, guided inputs, and named controls for serializing callbacks
or losing an error. Exercise real storage entry points in a separate
admission step with explicit synchronization for sequential devices.
