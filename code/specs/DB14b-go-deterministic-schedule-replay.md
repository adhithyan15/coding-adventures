# DB14b — Replay a bounded worker schedule

Replay the caller's exact actor choices and preserve the first
terminal state or refused turn. Record which commands executed and
which phase changes a later parallel harness must reproduce.
[Worker state model](DB14a-go-deterministic-schedule-state.md)

Add the Go package `storage-schedule-replay`.

```go
const MaxTurns = 4096

type Outcome uint8

const (
    Completed Outcome = iota + 1
    Blocked
    Exhausted
    Refused
)

type Observation struct {
    Command     storageschedulestate.Command
    ActorPhase  storageschedulestate.Phase
    TargetPhase storageschedulestate.Phase
}

type Result struct {
    State   storageschedulestate.State
    Applied int
    Outcome Outcome
    Trace   []Observation
}

type TurnError struct {
    Index int
    Cause error
}

func Replay(start storageschedulestate.State, commands []storageschedulestate.Command) (Result, error)
```

Reject more than `MaxTurns` commands first with `ErrTurnLimit`.
Reject an uninitialized state with the existing scheduler
`ErrState`. Both return the zero result before allocating a trace.

At entry and after each successful command, check the current state.
All tasks Finished yields Completed. No runnable task and at least
one Parked yields Blocked. Preserve the remaining input commands
by reporting the exact number already applied. If tasks remain
runnable and all commands have been consumed, return Exhausted.

Otherwise apply the next command through the base state transition.
A successful command appends one independent observation of the command
and its actor's resulting phase. For Wake, include the target's
resulting phase. Store zero target phase for other commands.

At the first refusal, return Refused with the previous state,
successful prefix count and exact detached prefix observations.
Return a `TurnError` with the zero-based refused command index
and the exact lower cause. Implement `Unwrap` to expose that cause.
The failed command and any later commands have no effects.
Keep the caller's command slice unchanged. The caller holds it
stable during the call.

Run all short histories over a few tasks and seeded long histories
against an independent oracle. Cover terminal before any turn,
terminal mid-input, live exhaustion, first invalid actor or wake,
trace detachment, maximum length and one-over. Run both build lists,
race, vet, tidy, 386, guided fuzzing and named controls for consuming
after a blocked state or hiding the first refusal.
