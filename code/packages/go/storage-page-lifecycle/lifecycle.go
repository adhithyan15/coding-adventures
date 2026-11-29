// Package storagepagelifecycle reduces one relative page's durable ownership lifecycle.
package storagepagelifecycle

import "errors"

const maxPortableGeneration uint64 = 9_007_199_254_740_991

var (
	ErrState               = errors.New("page lifecycle state is invalid")
	ErrAction              = errors.New("page lifecycle action is invalid")
	ErrGeneration          = errors.New("page lifecycle generation does not match")
	ErrTransition          = errors.New("page lifecycle transition is not admitted")
	ErrBoundary            = errors.New("page lifecycle epoch or commit rank is invalid")
	ErrGenerationExhausted = errors.New("page lifecycle generation is exhausted")
)

// Phase identifies the page's current ownership state.
type Phase uint8

const (
	Unallocated Phase = iota
	Reserved
	Live
	Retired
	Reusable
)

// State is one page's generation and its phase-specific publication metadata.
type State struct {
	Phase      Phase
	Generation uint64
	Epoch      uint64
	CommitLSN  uint64
}

// Action identifies a requested lifecycle transition.
type Action uint8

const (
	Reserve Action = iota + 1
	Link
	Retire
	MakeReusable
)

// Command carries the exact generation and, for retirement, its durability rank.
type Command struct {
	Action             Action
	ExpectedGeneration uint64
	Epoch              uint64
	CommitLSN          uint64
}

// Apply validates in a fixed order and returns the original state on every
// refusal. It performs no storage or ownership effects.
func Apply(current State, command Command) (State, error) {
	if err := Validate(current); err != nil {
		return current, err
	}
	if command.Action < Reserve || command.Action > MakeReusable {
		return current, ErrAction
	}
	if command.ExpectedGeneration != current.Generation {
		return current, ErrGeneration
	}
	if !sourceAdmits(current.Phase, command.Action) {
		return current, ErrTransition
	}
	if !validBoundary(command) {
		return current, ErrBoundary
	}
	if command.Action == Reserve && current.Phase == Reusable && current.Generation == maxPortableGeneration {
		return current, ErrGenerationExhausted
	}

	next := current
	switch command.Action {
	case Reserve:
		next.Phase = Reserved
		next.Generation++
		next.Epoch, next.CommitLSN = 0, 0
	case Link:
		next.Phase = Live
	case Retire:
		next.Phase = Retired
		next.Epoch, next.CommitLSN = command.Epoch, command.CommitLSN
	case MakeReusable:
		next.Phase = Reusable
		next.Epoch, next.CommitLSN = 0, 0
	}
	return next, nil
}

func validState(state State) bool {
	switch state.Phase {
	case Unallocated:
		return state == (State{})
	case Reserved, Live, Reusable:
		return state.Generation > 0 && state.Generation <= maxPortableGeneration && state.Epoch == 0 && state.CommitLSN == 0
	case Retired:
		return state.Generation > 0 && state.Generation <= maxPortableGeneration &&
			state.Epoch > 0 && state.Epoch <= maxPortableGeneration &&
			state.CommitLSN > 0 && state.CommitLSN <= maxPortableGeneration
	default:
		return false
	}
}

// Validate checks whether a state obeys its phase-specific portable fields.
func Validate(state State) error {
	if !validState(state) {
		return ErrState
	}
	return nil
}

func sourceAdmits(phase Phase, action Action) bool {
	switch action {
	case Reserve:
		return phase == Unallocated || phase == Reusable
	case Link:
		return phase == Reserved
	case Retire:
		return phase == Live
	case MakeReusable:
		return phase == Retired
	default:
		return false
	}
}

func validBoundary(command Command) bool {
	if command.Action == Retire {
		return command.Epoch > 0 && command.Epoch <= maxPortableGeneration &&
			command.CommitLSN > 0 && command.CommitLSN <= maxPortableGeneration
	}
	return command.Epoch == 0 && command.CommitLSN == 0
}
