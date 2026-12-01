# storage-schedule-state

`storage-schedule-state` is a pure value model for replayable worker schedules. It records task IDs and their `Runnable`, `Parked`, or `Finished` phases, then applies explicit `Yield`, `Park`, `Wake`, and `Finish` commands. It does not create goroutines or choose actors: a separate test harness supplies each next actor and can replay the same schedule deterministically.

```go
state, err := storageschedulestate.New(3)
if err != nil { return err }
state, err = storageschedulestate.Apply(state, storageschedulestate.Command{Actor: 1, Action: storageschedulestate.Park})
if err != nil { return err }
state, err = storageschedulestate.Apply(state, storageschedulestate.Command{Actor: 2, Action: storageschedulestate.Wake, Target: 1})
tasks := storageschedulestate.Snapshot(state)
```

Snapshots are detached and ordered by task ID. Every refusal returns the original immutable state and a stable sentinel error; command validation follows the order documented in the package specification.
