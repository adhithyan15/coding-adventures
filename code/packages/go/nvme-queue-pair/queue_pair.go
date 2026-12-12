// Package nvmequeuepair composes one submission ring and completion ring while
// retaining command-ID ownership until the host consumes its completion.
package nvmequeuepair

import (
	"errors"

	nvmecompletionring "github.com/adhithyan15/coding-adventures/code/packages/go/nvme-completion-ring"
	nvmesubmissionring "github.com/adhithyan15/coding-adventures/code/packages/go/nvme-submission-ring"
)

// MaxOutstanding bounds the number of command IDs owned by a queue pair.
const MaxOutstanding = 64

// Stage records how far the queue pair has advanced a command.
type Stage uint8

const (
	// Submitted commands have been host-written, but not necessarily fetched.
	Submitted Stage = iota + 1
	// Fetched commands have been consumed from the visible submission ring.
	Fetched
	// CompletionPosted commands remain owned until the host polls their CQE.
	CompletionPosted
)

var (
	// ErrOutstandingLimit reports an invalid configured ownership bound.
	ErrOutstandingLimit = errors.New("outstanding command limit is outside 1..64")
	// ErrState reports an uninitialized queue pair.
	ErrState = errors.New("queue-pair state is uninitialized")
	// ErrDuplicateID reports an ID already owned at any lifecycle stage.
	ErrDuplicateID = errors.New("command ID is already owned")
	// ErrOutstandingFull reports that all configured ownership slots are used.
	ErrOutstandingFull = errors.New("outstanding command limit is full")
	// ErrUnknownID reports a completion attempt for an ID not owned by the pair.
	ErrUnknownID = errors.New("command ID is not owned")
	// ErrCommandStage reports that an owned command has not been fetched.
	ErrCommandStage = errors.New("command is not in the fetched stage")
)

// Ownership is one command ID and its current lifecycle stage.
type Ownership struct {
	CommandID uint16
	Stage     Stage
}

// State is an immutable queue-pair value. The fixed sorted ownership array
// keeps prior states independent without retaining caller-owned memory.
type State struct {
	submission nvmesubmissionring.State
	completion nvmecompletionring.State
	limit      uint8
	owned      [MaxOutstanding]Ownership
	ownedCount uint8
}

// View contains detached physical ring snapshots and sorted owned IDs.
type View struct {
	Submission nvmesubmissionring.View
	Completion nvmecompletionring.View
	Owned      []Ownership
}

// New creates both rings after validating their depths and the ownership bound
// in the specified order.
func New(submissionDepth, completionDepth, maxOutstanding int) (State, error) {
	submission, err := nvmesubmissionring.New(submissionDepth)
	if err != nil {
		return State{}, err
	}
	completion, err := nvmecompletionring.New(completionDepth)
	if err != nil {
		return State{}, err
	}
	if maxOutstanding < 1 || maxOutstanding > MaxOutstanding {
		return State{}, ErrOutstandingLimit
	}
	return State{submission: submission, completion: completion, limit: uint8(maxOutstanding)}, nil
}

// HostWrite claims an ID and stages the exact command in the submission ring.
func HostWrite(state State, command nvmesubmissionring.Command) (State, error) {
	if !validState(state) {
		return state, ErrState
	}
	if _, found := findOwner(&state, command.CommandID); found {
		return state, ErrDuplicateID
	}
	if state.ownedCount >= state.limit {
		return state, ErrOutstandingFull
	}
	submission, err := nvmesubmissionring.HostWrite(state.submission, command)
	if err != nil {
		return state, err
	}
	next := state
	next.submission = submission
	next.insertOwner(Ownership{CommandID: command.CommandID, Stage: Submitted})
	return next, nil
}

// RingTailDoorbell publishes all commands currently staged by the host.
func RingTailDoorbell(state State) (State, error) {
	if !validState(state) {
		return state, ErrState
	}
	submission, err := nvmesubmissionring.RingTailDoorbell(state.submission)
	if err != nil {
		return state, err
	}
	next := state
	next.submission = submission
	return next, nil
}

// DeviceFetch consumes the next visible submission command and advances its
// ownership from Submitted to Fetched.
func DeviceFetch(state State) (State, nvmesubmissionring.Command, bool, error) {
	if !validState(state) {
		return state, nvmesubmissionring.Command{}, false, ErrState
	}
	submission, command, ok, err := nvmesubmissionring.DeviceFetch(state.submission)
	if err != nil || !ok {
		return state, nvmesubmissionring.Command{}, false, err
	}
	next := state
	next.submission = submission
	index, found := findOwner(&next, command.CommandID)
	if !found || next.owned[index].Stage != Submitted {
		return state, nvmesubmissionring.Command{}, false, ErrState
	}
	next.owned[index].Stage = Fetched
	return next, command, true, nil
}

// DeviceComplete posts a completion for a fetched command. If the completion
// ring is full, ownership remains Fetched so the controller can retry.
func DeviceComplete(state State, commandID, status uint16) (State, error) {
	if !validState(state) {
		return state, ErrState
	}
	index, found := findOwner(&state, commandID)
	if !found {
		return state, ErrUnknownID
	}
	if state.owned[index].Stage != Fetched {
		return state, ErrCommandStage
	}
	completion, err := nvmecompletionring.Post(state.completion, commandID, status)
	if err != nil {
		return state, err
	}
	next := state
	next.completion = completion
	next.owned[index].Stage = CompletionPosted
	return next, nil
}

// HostPoll consumes the next phase-valid completion and releases its ID.
func HostPoll(state State) (State, nvmecompletionring.Entry, bool, error) {
	if !validState(state) {
		return state, nvmecompletionring.Entry{}, false, ErrState
	}
	completion, entry, ok, err := nvmecompletionring.Poll(state.completion)
	if err != nil || !ok {
		return state, nvmecompletionring.Entry{}, false, err
	}
	next := state
	next.completion = completion
	index, found := findOwner(&next, entry.CommandID)
	if !found || next.owned[index].Stage != CompletionPosted {
		return state, nvmecompletionring.Entry{}, false, ErrState
	}
	next.removeOwner(index)
	return next, entry, true, nil
}

// Snapshot returns owned copies of both lower-ring views and sorted ownership.
func Snapshot(state State) (View, error) {
	if !validState(state) {
		return View{}, ErrState
	}
	submission, err := nvmesubmissionring.Snapshot(state.submission)
	if err != nil {
		return View{}, err
	}
	completion, err := nvmecompletionring.Snapshot(state.completion)
	if err != nil {
		return View{}, err
	}
	owned := make([]Ownership, int(state.ownedCount))
	copy(owned, state.owned[:state.ownedCount])
	return View{Submission: submission, Completion: completion, Owned: owned}, nil
}

func validState(state State) bool { return state.limit > 0 && state.limit <= MaxOutstanding }

func findOwner(state *State, commandID uint16) (int, bool) {
	for index := 0; index < int(state.ownedCount); index++ {
		if state.owned[index].CommandID == commandID {
			return index, true
		}
	}
	return 0, false
}

func (state *State) insertOwner(owner Ownership) {
	index := 0
	for index < int(state.ownedCount) && state.owned[index].CommandID < owner.CommandID {
		index++
	}
	copy(state.owned[index+1:state.ownedCount+1], state.owned[index:state.ownedCount])
	state.owned[index] = owner
	state.ownedCount++
}

func (state *State) removeOwner(index int) {
	copy(state.owned[index:state.ownedCount-1], state.owned[index+1:state.ownedCount])
	state.ownedCount--
	state.owned[state.ownedCount] = Ownership{}
}
