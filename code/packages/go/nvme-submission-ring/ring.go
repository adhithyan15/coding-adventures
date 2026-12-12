// Package nvmesubmissionring models host publication and device consumption
// through a bounded NVMe submission ring.
package nvmesubmissionring

import "errors"

// MaxDepth is the largest physical ring supported by the model.
const MaxDepth = 64

var (
	// ErrDepth reports a ring depth outside the supported range 2..64.
	ErrDepth = errors.New("submission ring depth is outside 2..64")
	// ErrState reports an uninitialized submission ring.
	ErrState = errors.New("submission ring state is uninitialized")
	// ErrFull reports that the one-empty-slot ring has no host-write capacity.
	ErrFull = errors.New("submission ring has no host-write capacity")
)

// Command is the exact command value stored in a physical slot.
type Command struct {
	CommandID uint16
	Opcode    uint8
	LBA       uint64
}

// State is an immutable fixed-size ring value with separate host, doorbell
// and device cursors.
type State struct {
	depth        uint8
	hostTail     uint8
	doorbellTail uint8
	deviceHead   uint8
	slots        [MaxDepth]Command
}

// View owns a copy of all physical slots and the externally observable
// producer/publication/consumer positions.
type View struct {
	Slots        []Command
	HostTail     int
	DoorbellTail int
	DeviceHead   int
	Pending      int
	Visible      int
}

// New creates an empty ring. One physical slot is reserved to distinguish
// full from empty when the producer and consumer cursors are equal.
func New(depth int) (State, error) {
	if depth < 2 || depth > MaxDepth {
		return State{}, ErrDepth
	}
	return State{depth: uint8(depth)}, nil
}

// HostWrite stages one exact command without making it visible to the device.
func HostWrite(state State, command Command) (State, error) {
	if !validState(state) {
		return state, ErrState
	}
	newTail := advance(state.hostTail, state.depth)
	if newTail == state.deviceHead {
		return state, ErrFull
	}
	next := state
	next.slots[next.hostTail] = command
	next.hostTail = newTail
	return next, nil
}

// RingTailDoorbell publishes every command staged by HostWrite.
func RingTailDoorbell(state State) (State, error) {
	if !validState(state) {
		return state, ErrState
	}
	next := state
	next.doorbellTail = next.hostTail
	return next, nil
}

// DeviceFetch returns the oldest command visible to the device. Consumed
// command bytes remain in their physical slots as stale storage.
func DeviceFetch(state State) (State, Command, bool, error) {
	if !validState(state) {
		return state, Command{}, false, ErrState
	}
	if state.doorbellTail == state.deviceHead {
		return state, Command{}, false, nil
	}
	command := state.slots[state.deviceHead]
	next := state
	next.deviceHead = advance(next.deviceHead, next.depth)
	return next, command, true, nil
}

// Snapshot returns a detached copy of every physical slot and ring counter.
func Snapshot(state State) (View, error) {
	if !validState(state) {
		return View{}, ErrState
	}
	slots := make([]Command, int(state.depth))
	copy(slots, state.slots[:state.depth])
	return View{
		Slots: slots, HostTail: int(state.hostTail), DoorbellTail: int(state.doorbellTail),
		DeviceHead: int(state.deviceHead),
		Pending:    cursorDistance(state.deviceHead, state.hostTail, state.depth),
		Visible:    cursorDistance(state.deviceHead, state.doorbellTail, state.depth),
	}, nil
}

func validState(state State) bool {
	// Every cursor and counter is private; configured states are made only by
	// New and the transitions above.
	return state.depth >= 2 && state.depth <= MaxDepth
}

func advance(index, depth uint8) uint8 {
	index++
	if index == depth {
		return 0
	}
	return index
}

func cursorDistance(from, to, depth uint8) int {
	if to >= from {
		return int(to - from)
	}
	return int(depth - from + to)
}
