// Package storageschedulereplay replays a bounded sequence of explicit actor
// choices without creating goroutines or changing the caller's schedule.
package storageschedulereplay

import (
	"errors"
	"fmt"

	storageschedulestate "github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state"
)

// MaxTurns bounds one replay and its retained observation trace.
const MaxTurns = 4096

// Outcome records why replay stopped.
type Outcome uint8

const (
	Completed Outcome = iota + 1
	Blocked
	Exhausted
	Refused
)

// Observation captures the resulting phases after one successful command.
type Observation struct {
	Command     storageschedulestate.Command
	ActorPhase  storageschedulestate.Phase
	TargetPhase storageschedulestate.Phase
}

// Result owns its trace and the immutable value state reached by replay.
type Result struct {
	State   storageschedulestate.State
	Applied int
	Outcome Outcome
	Trace   []Observation
}

// TurnError identifies the first refused command and preserves its exact cause.
type TurnError struct {
	Index int
	Cause error
}

var ErrTurnLimit = errors.New("schedule exceeds maximum turn count")

// Error formats the refused turn and preserves its cause for errors.Is/As.
func (e *TurnError) Error() string {
	return fmt.Sprintf("turn %d: %v", e.Index, e.Cause)
}

// Unwrap exposes the typed scheduler refusal that stopped replay.
func (e *TurnError) Unwrap() error { return e.Cause }

// Replay applies caller-selected actors in order. The caller keeps commands
// stable during the call; the returned trace is newly allocated and detached.
func Replay(start storageschedulestate.State, commands []storageschedulestate.Command) (Result, error) {
	if len(commands) > MaxTurns {
		return Result{}, ErrTurnLimit
	}
	if len(storageschedulestate.Snapshot(start)) == 0 {
		return Result{}, storageschedulestate.ErrState
	}

	result := Result{State: start, Trace: make([]Observation, 0, len(commands))}
	if outcome, terminal := terminalOutcome(result.State); terminal {
		result.Outcome = outcome
		return result, nil
	}

	for index, command := range commands {
		next, err := storageschedulestate.Apply(result.State, command)
		if err != nil {
			result.Outcome = Refused
			return result, &TurnError{Index: index, Cause: err}
		}

		phases := storageschedulestate.Snapshot(next)
		observation := Observation{
			Command:    command,
			ActorPhase: phases[int(command.Actor-1)].Phase,
		}
		if command.Action == storageschedulestate.Wake {
			observation.TargetPhase = phases[int(command.Target-1)].Phase
		}
		result.State = next
		result.Applied++
		result.Trace = append(result.Trace, observation)

		if outcome, terminal := terminalOutcome(result.State); terminal {
			result.Outcome = outcome
			return result, nil
		}
	}
	result.Outcome = Exhausted
	return result, nil
}

// terminalOutcome is called only after a valid start or a successful transition.
func terminalOutcome(state storageschedulestate.State) (Outcome, bool) {
	tasks := storageschedulestate.Snapshot(state)
	runnable := 0
	parked := 0
	allFinished := true
	for _, task := range tasks {
		switch task.Phase {
		case storageschedulestate.Runnable:
			runnable++
			allFinished = false
		case storageschedulestate.Parked:
			parked++
			allFinished = false
		case storageschedulestate.Finished:
		}
	}
	if allFinished {
		return Completed, true
	}
	if runnable == 0 && parked > 0 {
		return Blocked, true
	}
	return 0, false
}
