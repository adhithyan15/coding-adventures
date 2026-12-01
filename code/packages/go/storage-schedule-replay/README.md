# storage-schedule-replay

`storage-schedule-replay` executes a caller-supplied sequence of actor choices against the pure `storage-schedule-state` model. It stops as soon as the schedule completes, blocks, consumes its input, or encounters a refused turn. Refusals retain the successful prefix and wrap the exact lower error in a zero-based `TurnError`.

The replay is bounded to 4,096 commands. The input slice is never changed, and observations are returned in a detached trace with the resulting actor phase and (for Wake) target phase.

```go
result, err := storageschedulereplay.Replay(state, commands)
if err != nil {
    var turnErr *storageschedulereplay.TurnError
    if errors.As(err, &turnErr) {
        // turnErr.Index identifies the first refused command.
    }
}
```

This package is deliberately sequential and deterministic. A separate harness can use each trace entry to reproduce synchronization boundaries in actual worker tests.
