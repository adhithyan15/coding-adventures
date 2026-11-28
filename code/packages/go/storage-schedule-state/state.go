// Package storageschedulestate models deterministic worker turns as immutable
// values. A test harness can replay the same actor commands without launching
// goroutines or depending on host scheduling.
package storageschedulestate

import "errors"

// MaxTasks bounds each schedule so state snapshots have a fixed, auditable domain.
const MaxTasks = 64

// Phase is the lifecycle phase of one task.
type Phase uint8

const (
	Runnable Phase = iota + 1
	Parked
	Finished
)

// Action is one deterministic command applied to a schedule.
type Action uint8

const (
	Yield Action = iota + 1
	Park
	Wake
	Finish
)

// Command identifies the task taking the turn, the action, and optional wake target.
type Command struct {
	Actor  uint8
	Action Action
	Target uint8
}

// Task is one detached entry in an ordered schedule snapshot.
type Task struct {
	ID    uint8
	Phase Phase
}

// State is a private fixed-size value. Copying it copies every task phase.
type State struct {
	count  uint8
	phases [MaxTasks]Phase
}

var (
	ErrTaskCount   = errors.New("task count must be between 1 and 64")
	ErrState       = errors.New("schedule state is uninitialized or malformed")
	ErrAction      = errors.New("unknown schedule action")
	ErrActor       = errors.New("actor ID is outside the schedule")
	ErrActorPhase  = errors.New("actor is not runnable")
	ErrTarget      = errors.New("target is invalid for this action")
	ErrTargetPhase = errors.New("wake target is not parked")
)

// New creates tasks 1..taskCount, all Runnable. Invalid counts return zero state.
func New(taskCount uint8) (State, error) {
	if taskCount == 0 || taskCount > MaxTasks {
		return State{}, ErrTaskCount
	}
	state := State{count: taskCount}
	for i := 0; i < int(taskCount); i++ {
		state.phases[i] = Runnable
	}
	return state, nil
}

// Apply returns the next state without changing state. Refusals preserve the
// exact input value and follow the documented initialization/action/actor/phase/
// target order.
func Apply(state State, command Command) (State, error) {
	if !validState(state) {
		return state, ErrState
	}
	if command.Action < Yield || command.Action > Finish {
		return state, ErrAction
	}
	if command.Actor == 0 || command.Actor > state.count {
		return state, ErrActor
	}
	actorIndex := int(command.Actor - 1)
	if state.phases[actorIndex] != Runnable {
		return state, ErrActorPhase
	}

	next := state
	switch command.Action {
	case Yield:
		if command.Target != 0 {
			return state, ErrTarget
		}
	case Park:
		if command.Target != 0 {
			return state, ErrTarget
		}
		next.phases[actorIndex] = Parked
	case Wake:
		if command.Target == 0 || command.Target > state.count || command.Target == command.Actor {
			return state, ErrTarget
		}
		targetIndex := int(command.Target - 1)
		if state.phases[targetIndex] != Parked {
			return state, ErrTargetPhase
		}
		next.phases[targetIndex] = Runnable
	case Finish:
		if command.Target != 0 {
			return state, ErrTarget
		}
		next.phases[actorIndex] = Finished
	}
	return next, nil
}

// Snapshot returns fresh ordered records. Mutating its slice cannot affect state.
func Snapshot(state State) []Task {
	if !validState(state) {
		return []Task{}
	}
	tasks := make([]Task, int(state.count))
	for i := 0; i < int(state.count); i++ {
		tasks[i] = Task{ID: uint8(i + 1), Phase: state.phases[i]}
	}
	return tasks
}

func validState(state State) bool {
	if state.count == 0 || state.count > MaxTasks {
		return false
	}
	for i := 0; i < int(state.count); i++ {
		phase := state.phases[i]
		if phase != Runnable && phase != Parked && phase != Finished {
			return false
		}
	}
	for i := int(state.count); i < MaxTasks; i++ {
		if state.phases[i] != 0 {
			return false
		}
	}
	return true
}
