package storageleveldbreadwrite

import (
	"errors"
	"io/fs"

	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalretirementexecute "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-execute"
	storageleveldbwalretirementplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-plan"
)

var (
	// ErrInvalidRetirementTicket reports a zero or incomplete ticket.
	ErrInvalidRetirementTicket = errors.New("LevelDB WAL retirement: invalid ticket")
	// ErrForeignRetirementTicket reports a ticket minted by another DB owner.
	ErrForeignRetirementTicket = errors.New("LevelDB WAL retirement: ticket belongs to another owner")
	// ErrConsumedRetirementTicket reports a ticket whose directory sync was acknowledged.
	ErrConsumedRetirementTicket = errors.New("LevelDB WAL retirement: ticket already completed")
	// ErrStaleRetirementTicket reports that a target is selected or live in the current owner view.
	ErrStaleRetirementTicket = errors.New("LevelDB WAL retirement: ticket target is selected or live")
)

type retirementTicketState struct {
	owner  *state
	input  storageleveldbwalretirementplan.Input
	remove []storageleveldbwalcatalog.Log
	done   bool
}

// WALRetirementTicket is an opaque, copy-safe authorization to retry one
// uncertain retirement from Flush. Copies share one disposition. The ticket
// carries exact captured names and is valid only for its originating DB.
type WALRetirementTicket struct{ ticket *retirementTicketState }

func newWALRetirementTicket(owner *state, input storageleveldbwalretirementplan.Input, remove []storageleveldbwalcatalog.Log) WALRetirementTicket {
	input.RetirementLogs = append([]storageleveldbwalcatalog.Log(nil), input.RetirementLogs...)
	return WALRetirementTicket{ticket: &retirementTicketState{
		owner:  owner,
		input:  input,
		remove: append([]storageleveldbwalcatalog.Log(nil), remove...),
	}}
}

// RetryRetirement repeats the captured remove pass and directory sync after an
// uncertain Flush retirement. It rechecks that every exact target remains
// unselected and absent from both live writer slots before invoking effects.
// Revalidation uses the latest acknowledged, installed MANIFEST but never adds
// names beyond the ticket's original eligible set. A ticket is caller held,
// not queued in DB state. Failed attempts remain retryable; an acknowledged
// directory sync consumes all copied aliases.
// The DB keeps its namespace lease until this operation finishes, and ordinary
// reads and writes remain available while callbacks run.
func (db DB) RetryRetirement(ticket WALRetirementTicket) (storageleveldbwalretirementexecute.Receipt, error) {
	if db.state == nil {
		return storageleveldbwalretirementexecute.Receipt{}, fs.ErrClosed
	}
	state := db.state
	state.mu.Lock()
	if state.closed {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, fs.ErrClosed
	}
	if ticket.ticket == nil || ticket.ticket.owner == nil || len(ticket.ticket.remove) == 0 {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, ErrInvalidRetirementTicket
	}
	if ticket.ticket.owner != state {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, ErrForeignRetirementTicket
	}
	if ticket.ticket.done {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, ErrConsumedRetirementTicket
	}
	if state.flushDone != nil {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, ErrFlushInProgress
	}
	if err := validateRetirementTicketLocked(state, ticket.ticket); err != nil {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, err
	}
	done := make(chan struct{})
	state.flushDone = done
	input := ticket.ticket.input
	state.mu.Unlock()

	defer func() {
		state.mu.Lock()
		close(done)
		state.flushDone = nil
		state.mu.Unlock()
	}()
	receipt, err := storageleveldbwalretirementexecute.Execute(input, state.rotationDir)
	if receipt.Stage == storageleveldbwalretirementexecute.StageDurable && err == nil {
		state.mu.Lock()
		ticket.ticket.done = true
		state.mu.Unlock()
	}
	return receipt, err
}

func validateRetirementTicketLocked(state *state, ticket *retirementTicketState) error {
	current := state.older.Manifest.Snapshot.Counters
	names := make([]string, len(ticket.remove))
	for index, log := range ticket.remove {
		if log.Number == state.wal.ActiveLog.Number || (state.pending != nil && log.Number == state.pending.ActiveLog.Number) {
			return ErrStaleRetirementTicket
		}
		names[index] = log.Name
	}
	selected, err := storageleveldbwalcatalog.Select(names, current.LogNumber, current.PrevLogNumber)
	if err != nil {
		return err
	}
	if len(selected) != 0 {
		return ErrStaleRetirementTicket
	}
	return nil
}
