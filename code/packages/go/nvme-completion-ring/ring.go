// Package nvmecompletionring models a bounded phase-tagged completion ring.
package nvmecompletionring

import "errors"

// MaxDepth bounds the physical ring size.
const MaxDepth = 64

var (
	ErrDepth = errors.New("completion ring depth is outside 1..64")
	ErrState = errors.New("completion ring state is uninitialized or malformed")
	ErrFull  = errors.New("completion ring has no producer credits")
)

// Entry is one physical completion slot.
type Entry struct {
	CommandID uint16
	Status    uint16
	Phase     bool
}

// State is a fixed-size immutable completion-ring value.
type State struct {
	depth         uint8
	producer      uint8
	consumer      uint8
	producerPhase bool
	consumerPhase bool
	occupied      uint8
	slots         [MaxDepth]Entry
}

// View owns a copy of every physical ring slot and the cursor state.
type View struct {
	Slots         []Entry
	Producer      int
	Consumer      int
	ProducerPhase bool
	ConsumerPhase bool
	Occupied      int
}

// New creates an empty ring with both expected phases initially true.
func New(depth int) (State, error) {
	if depth < 1 || depth > MaxDepth {
		return State{}, ErrDepth
	}
	return State{depth: uint8(depth), producerPhase: true, consumerPhase: true}, nil
}

// Post writes a completion into the producer slot and consumes one free credit.
func Post(state State, commandID, status uint16) (State, error) {
	if !validState(state) {
		return state, ErrState
	}
	if state.occupied == state.depth {
		return state, ErrFull
	}
	next := state
	next.slots[next.producer] = Entry{CommandID: commandID, Status: status, Phase: next.producerPhase}
	next.occupied++
	next.producer++
	if next.producer == next.depth {
		next.producer = 0
		next.producerPhase = !next.producerPhase
	}
	return next, nil
}

// Poll consumes the next physical slot only when its phase matches the
// consumer's expected phase. A mismatch is an empty observation, not an error.
func Poll(state State) (State, Entry, bool, error) {
	if !validState(state) {
		return state, Entry{}, false, ErrState
	}
	entry := state.slots[state.consumer]
	if entry.Phase != state.consumerPhase {
		return state, Entry{}, false, nil
	}
	next := state
	next.consumer++
	if next.consumer == next.depth {
		next.consumer = 0
		next.consumerPhase = !next.consumerPhase
	}
	next.occupied--
	return next, entry, true, nil
}

// Snapshot returns all physical slot values and cursor state in owned storage.
func Snapshot(state State) (View, error) {
	if !validState(state) {
		return View{}, ErrState
	}
	slots := make([]Entry, int(state.depth))
	copy(slots, state.slots[:state.depth])
	return View{
		Slots: slots, Producer: int(state.producer), Consumer: int(state.consumer),
		ProducerPhase: state.producerPhase, ConsumerPhase: state.consumerPhase,
		Occupied: int(state.occupied),
	}, nil
}

func validState(state State) bool {
	// All fields except depth are private, so nonzero configured states can
	// only come from New or a copy of a state returned by this package.
	return state.depth > 0 && state.depth <= MaxDepth
}
