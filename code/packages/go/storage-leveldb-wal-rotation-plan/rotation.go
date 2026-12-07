// Package storageleveldbwalrotationplan composes a pure candidate for rotating
// LevelDB's active write-ahead log. It creates no files and changes no live
// writer, memtable, or cursor.
package storageleveldbwalrotationplan

import (
	"errors"
	"fmt"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
)

var (
	// ErrNoActiveWAL means the source state does not name an active WAL.
	ErrNoActiveWAL = errors.New("rotation requires an active WAL")
	// ErrImmutablePending means a previous immutable run must be drained first.
	ErrImmutablePending = errors.New("rotation already has an immutable run pending")
	// ErrSequenceOutOfRange means LastSequence exceeds LevelDB's 56-bit range.
	ErrSequenceOutOfRange = errors.New("last sequence exceeds LevelDB's maximum")
	// ErrCursorNotAdvanced means the reserved WAL would not be newer than the active WAL.
	ErrCursorNotAdvanced = errors.New("file-number cursor does not advance past active WAL")
)

// ImmutableRun describes the in-memory run being made immutable. WAL identifies
// the log whose records protect that run before its table is published.
type ImmutableRun struct {
	WAL            uint64
	SequenceCutoff uint64
}

// State is the minimal live rotation state used by this pure plan. HasPending
// distinguishes an absent run from a zero-valued ImmutableRun.
type State struct {
	ActiveWAL    uint64
	LastSequence uint64
	HasPending   bool
	Pending      ImmutableRun
}

// Plan contains the candidate state and the file-number reservation for the
// new active WAL. Its values are detached; the ticket's terminal disposition
// is shared across copies by the lower reservation package.
type Plan struct {
	Previous   State
	Candidate  State
	OldWALName string
	NewWALName string
	NextCursor storageleveldbfilenumberreservation.Cursor
	Ticket     storageleveldbfilenumberreservation.Ticket
}

// PlanRotation describes a rotation without performing filesystem or writer
// effects. First-refusal order is: active WAL, existing pending run, sequence
// range, file-number reservation, candidate monotonicity, then file-name
// formatting. The input cursor must already account for all names discovered
// during recovery; this function additionally rejects reuse of the active WAL.
func PlanRotation(state State, cursor storageleveldbfilenumberreservation.Cursor) (Plan, error) {
	if state.ActiveWAL == 0 {
		return Plan{}, ErrNoActiveWAL
	}
	if state.HasPending {
		return Plan{}, ErrImmutablePending
	}
	if state.LastSequence > storageleveldbinternalkey.MaxSequence {
		return Plan{}, fmt.Errorf("last sequence %d: %w", state.LastSequence, ErrSequenceOutOfRange)
	}

	newNumber, nextCursor, ticket, err := cursor.ReserveTicket()
	if err != nil {
		return Plan{}, fmt.Errorf("reserve successor WAL: %w", err)
	}
	if newNumber <= state.ActiveWAL {
		return Plan{}, fmt.Errorf("active WAL %d, candidate WAL %d: %w", state.ActiveWAL, newNumber, ErrCursorNotAdvanced)
	}

	oldName, err := storageleveldbfilename.Format(storageleveldbfilename.File{
		Kind: storageleveldbfilename.Log, Number: state.ActiveWAL,
	})
	if err != nil {
		return Plan{}, fmt.Errorf("format active WAL %d: %w", state.ActiveWAL, err)
	}
	newName, err := storageleveldbfilename.Format(storageleveldbfilename.File{
		Kind: storageleveldbfilename.Log, Number: newNumber,
	})
	if err != nil {
		return Plan{}, fmt.Errorf("format successor WAL %d: %w", newNumber, err)
	}

	candidate := State{
		ActiveWAL:    newNumber,
		LastSequence: state.LastSequence,
		HasPending:   true,
		Pending: ImmutableRun{
			WAL:            state.ActiveWAL,
			SequenceCutoff: state.LastSequence,
		},
	}
	return Plan{
		Previous:   state,
		Candidate:  candidate,
		OldWALName: oldName,
		NewWALName: newName,
		NextCursor: nextCursor,
		Ticket:     ticket,
	}, nil
}
