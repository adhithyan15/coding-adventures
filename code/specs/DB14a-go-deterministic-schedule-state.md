# DB14a — Model explicit worker turns for concurrency tests

Replayable schedules let a test choose which worker acts at each
shared-state boundary. Start with a pure state model whose turns,
parking, wakeups and completion can be reproduced in every port.
Later harnesses will use these decisions to control actual workers.
[Database backlog](DB00-database-backlog.md)

Add the Go package `storage-schedule-state`.

```go
const MaxTasks = 64

type Phase uint8

const (
    Runnable Phase = iota + 1
    Parked
    Finished
)

type Action uint8

const (
    Yield Action = iota + 1
    Park
    Wake
    Finish
)

type Command struct {
    Actor  uint8
    Action Action
    Target uint8
}

type Task struct {
    ID    uint8
    Phase Phase
}

type State struct { /* private representation */ }

func New(taskCount uint8) (State, error)
func Apply(state State, command Command) (State, error)
func Snapshot(state State) []Task
```

`New` requires one through 64 tasks. IDs start at one and all tasks
start Runnable. Return `ErrTaskCount` and the zero state on refusal.
An initialization failure and a zero state have an empty snapshot.
Successful snapshots contain independent records in ascending ID order.

`Apply` checks initialized state, action, actor ID, actor readiness, then
target. Use `ErrState`, `ErrAction`, `ErrActor`, `ErrActorPhase` and
`ErrTarget` for these refusals. Yield, Park and Finish require target
zero. Wake requires an existing target different from the actor and
the target must be Parked. Use `ErrTargetPhase` for a valid target in
another phase. Every error returns the exact original state.

Yield preserves the state. Park changes the actor to Parked. Wake
changes the exact target to Runnable and keeps the actor Runnable.
Finish changes the actor to Finished. Finished tasks receive no next
turn. A separate replay harness supplies the next actor explicitly
and checks for blocked progress and unconsumed commands.

Enumerate all published states and commands for a small task count.
Compare independent replay histories, all typed refusals, initialization
bounds, fixed-order snapshots and snapshot detachment. Support real
coverage-guided inputs across command sequences and retain mutants for
scheduling a parked or finished actor and waking an unparked task.
Run both build lists, race, vet, tidy and emulated 386.
