// Package storageioqueuestate models a bounded FIFO request queue with
// independently completable active requests.
package storageioqueuestate

import "errors"

// MaxDepth is the largest number of pending plus active requests.
const MaxDepth = 64

const maxRequestID uint64 = 9_007_199_254_740_991

var (
	ErrDepth        = errors.New("queue depth is outside 1..64")
	ErrState        = errors.New("queue state is uninitialized or malformed")
	ErrRequestID    = errors.New("request ID is outside the portable positive range")
	ErrDuplicate    = errors.New("request ID is already pending or active")
	ErrFull         = errors.New("queue is at its configured depth")
	ErrNoPending    = errors.New("queue has no pending request")
	ErrPendingIndex = errors.New("pending request index is out of range")
	ErrNotActive    = errors.New("request ID is not active")
)

// State is an immutable bounded queue value. Its fixed arrays make value copies
// independent and keep all list storage private.
type State struct {
	depth        uint8
	pendingCount uint8
	activeCount  uint8
	pending      [MaxDepth]uint64
	active       [MaxDepth]uint64
}

// View is a detached queue observation.
type View struct {
	Depth   int
	Pending []uint64
	Active  []uint64
}

// New constructs an empty queue with depth between one and MaxDepth.
func New(depth int) (State, error) {
	if depth < 1 || depth > MaxDepth {
		return State{}, ErrDepth
	}
	return State{depth: uint8(depth)}, nil
}

// Submit appends a new ID to the pending FIFO without changing earlier states.
func Submit(state State, id uint64) (State, error) {
	if !validState(state) {
		return state, ErrState
	}
	if id == 0 || id > maxRequestID {
		return state, ErrRequestID
	}
	for index := 0; index < int(state.pendingCount); index++ {
		if state.pending[index] == id {
			return state, ErrDuplicate
		}
	}
	for index := 0; index < int(state.activeCount); index++ {
		if state.active[index] == id {
			return state, ErrDuplicate
		}
	}
	if int(state.pendingCount)+int(state.activeCount) >= int(state.depth) {
		return state, ErrFull
	}
	next := state
	next.pending[next.pendingCount] = id
	next.pendingCount++
	return next, nil
}

// Dispatch activates the oldest pending ID and appends it to active order.
func Dispatch(state State) (State, uint64, error) {
	return DispatchAt(state, 0)
}

// DispatchAt activates the selected pending request and appends it to active
// order, preserving the relative order of every unselected pending request.
func DispatchAt(state State, index int) (State, uint64, error) {
	if !validState(state) {
		return state, 0, ErrState
	}
	if state.pendingCount == 0 {
		return state, 0, ErrNoPending
	}
	if index < 0 || index >= int(state.pendingCount) {
		return state, 0, ErrPendingIndex
	}
	next := state
	id := state.pending[index]
	copy(next.pending[index:], state.pending[index+1:int(state.pendingCount)])
	next.pendingCount--
	next.pending[next.pendingCount] = 0
	next.active[next.activeCount] = id
	next.activeCount++
	return next, id, nil
}

// Complete removes an ID from any position in the active list.
func Complete(state State, id uint64) (State, error) {
	if !validState(state) {
		return state, ErrState
	}
	if id == 0 || id > maxRequestID {
		return state, ErrRequestID
	}
	for index := 0; index < int(state.activeCount); index++ {
		if state.active[index] == id {
			next := state
			copy(next.active[index:], state.active[index+1:int(state.activeCount)])
			next.activeCount--
			next.active[next.activeCount] = 0
			return next, nil
		}
	}
	return state, ErrNotActive
}

// Snapshot returns pending FIFO order and active dispatch order in detached slices.
func Snapshot(state State) (View, error) {
	if !validState(state) {
		return View{}, ErrState
	}
	view := View{Depth: int(state.depth)}
	if state.pendingCount != 0 {
		view.Pending = append([]uint64(nil), state.pending[:state.pendingCount]...)
	}
	if state.activeCount != 0 {
		view.Active = append([]uint64(nil), state.active[:state.activeCount]...)
	}
	return view, nil
}

func validState(state State) bool {
	if state.depth == 0 || state.depth > MaxDepth || state.pendingCount > state.depth || state.activeCount > state.depth {
		return false
	}
	if int(state.pendingCount)+int(state.activeCount) > int(state.depth) {
		return false
	}
	for index := 0; index < int(state.pendingCount); index++ {
		id := state.pending[index]
		if id == 0 || id > maxRequestID {
			return false
		}
		for prior := 0; prior < index; prior++ {
			if state.pending[prior] == id {
				return false
			}
		}
	}
	for index := 0; index < int(state.activeCount); index++ {
		id := state.active[index]
		if id == 0 || id > maxRequestID {
			return false
		}
		for prior := 0; prior < int(state.pendingCount); prior++ {
			if state.pending[prior] == id {
				return false
			}
		}
		for prior := 0; prior < index; prior++ {
			if state.active[prior] == id {
				return false
			}
		}
	}
	for index := int(state.pendingCount); index < MaxDepth; index++ {
		if state.pending[index] != 0 {
			return false
		}
	}
	for index := int(state.activeCount); index < MaxDepth; index++ {
		if state.active[index] != 0 {
			return false
		}
	}
	return true
}
