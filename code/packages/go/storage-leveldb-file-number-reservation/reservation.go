// Package storageleveldbfilenumberreservation provides a pure, immutable cursor for
// reserving LevelDB file numbers. It does not persist reservations or perform
// filesystem operations; its owner must serialize updates and publish the
// successor cursor at the correct durability boundary.
package storageleveldbfilenumberreservation

import (
	"errors"
	"fmt"
	"math"
	"sync/atomic"
)

// ErrInvalidCursor reports a zero next-file number. LevelDB file numbers are
// positive; a persisted zero is advanced to one by Recover instead.
var ErrInvalidCursor = errors.New("leveldb file-number cursor must be positive")

// ErrExhausted reports that no representable successor cursor remains. The
// maximum uint64 file number is intentionally never allocated because doing so
// would wrap the next-file cursor.
var ErrExhausted = errors.New("leveldb file-number space exhausted")

// ErrNotLatestTicket reports that a ticket does not identify the latest
// ticketed reservation in the supplied cursor.
var ErrNotLatestTicket = errors.New("file-number ticket is not latest")

// ErrReleaseNotConfirmed reports that the ticket reached a terminal outcome
// that does not permit releasing the number.
var ErrReleaseNotConfirmed = errors.New("file-number release requires confirmed no effects")

// ErrTicketConsumed reports that a copy of this ticket already recorded a
// terminal effect outcome.
var ErrTicketConsumed = errors.New("file-number ticket was already consumed")

// ErrInvalidEffects reports an Effects value outside the declared outcomes.
var ErrInvalidEffects = errors.New("invalid filesystem effect outcome")

// Cursor has immutable numeric state and value semantics. Its zero value is
// invalid. Ticket identities are shared by copies solely to enforce one terminal
// ticket disposition; numeric Reserve returns an independent cursor.
type Cursor struct {
	next   uint64
	latest *ticketIdentity
}

// Effects records the terminal filesystem outcome for a reservation. Only
// EffectsConfirmedAbsent releases the number; uncertain and completed outcomes
// retire a matching ticket without changing the cursor.
type Effects uint8

const (
	// EffectsUncertain is the zero value; the caller cannot rule out an effect.
	EffectsUncertain Effects = iota
	// EffectsConfirmedAbsent means the caller confirms no filesystem effect occurred. It permits releasing the latest reservation.
	EffectsConfirmedAbsent
	// EffectsOccurred says some filesystem effect completed or may be visible.
	EffectsOccurred
)

// ticketIdentity has nonzero size so distinct reservations always have
// distinct pointer identities, even when they reuse the same number.
type ticketIdentity struct {
	consumed atomic.Bool
}

// Ticket is an opaque, copyable capability for one ticketed reservation.
// Copies share a one-shot identity; only the latest ticket may release.
type Ticket struct {
	identity *ticketIdentity
	number   uint64
}

// Number returns the file number represented by the ticket. A zero Ticket
// returns zero.
func (ticket Ticket) Number() uint64 { return ticket.number }

// NewLive constructs a cursor from an already-live next-file value. It raises
// that value above every named file number. A zero cursor is invalid, and a
// named MaxUint64 cannot be advanced without wrapping.
func NewLive(next uint64, named []uint64) (Cursor, error) {
	if next == 0 {
		return Cursor{}, ErrInvalidCursor
	}
	return advancePastNamed(next, named)
}

// Recover constructs a cursor from a persisted manifest NextFile value. VersionSet marks that persisted number used before reserving a new
// MANIFEST, so recovery begins at NextFile+1, then raises the floor above every
// named file number. Addition is checked before any cursor is returned.
func Recover(manifestNext uint64, named []uint64) (Cursor, error) {
	if manifestNext == math.MaxUint64 {
		return Cursor{}, fmt.Errorf("manifest next file %d: %w", manifestNext, ErrExhausted)
	}
	return advancePastNamed(manifestNext+1, named)
}

func advancePastNamed(next uint64, named []uint64) (Cursor, error) {
	for _, number := range named {
		if number == math.MaxUint64 {
			return Cursor{}, fmt.Errorf("named file %d: %w", number, ErrExhausted)
		}
		if candidate := number + 1; candidate > next {
			next = candidate
		}
	}
	return Cursor{next: next}, nil
}

// Next returns the next candidate file number. The zero value returns zero;
// callers can use Valid to distinguish it from a usable cursor.
func (cursor Cursor) Next() uint64 { return cursor.next }

// Valid reports whether the cursor has been initialized. An exhausted cursor
// at MaxUint64 is still valid, though Reserve cannot allocate from it.
func (cursor Cursor) Valid() bool { return cursor.next != 0 }

// Reserve returns the current candidate and its successor cursor. If the
// cursor is zero or already at MaxUint64, it returns an error and leaves the
// input unchanged. Thus MaxUint64 is never allocated and increment never wraps.
func (cursor Cursor) Reserve() (number uint64, successor Cursor, err error) {
	if cursor.next == 0 {
		return 0, cursor, ErrInvalidCursor
	}
	if cursor.next == math.MaxUint64 {
		return 0, cursor, ErrExhausted
	}
	return cursor.next, Cursor{next: cursor.next + 1}, nil
}

// ReserveTicket allocates the current candidate and returns a distinct ticket
// for a possible no-effect release. A later ticketed reservation supersedes
// this ticket. Existing Reserve callers retain their numeric API and do not
// create release tickets.
func (cursor Cursor) ReserveTicket() (number uint64, successor Cursor, ticket Ticket, err error) {
	number, successor, err = cursor.Reserve()
	if err != nil {
		return 0, cursor, Ticket{}, err
	}
	identity := &ticketIdentity{}
	successor.latest = identity
	ticket = Ticket{identity: identity, number: number}
	return number, successor, ticket, nil
}

// Release restores the ticket's number to the next candidate only when ticket
// identifies the receiver's latest ticketed allocation and no filesystem
// effect is confirmed. A matched uncertain or completed outcome consumes the
// ticket but returns the unchanged cursor, preventing a later release from
// recycling a possibly visible number. Invalid, stale, and sibling-branch
// tickets leave the valid ticket untouched. Copies of a Ticket share one
// terminal disposition.
func (cursor Cursor) Release(ticket Ticket, effects Effects) (Cursor, error) {
	if effects > EffectsOccurred {
		return cursor, ErrInvalidEffects
	}
	if ticket.identity == nil || ticket.identity != cursor.latest {
		return cursor, ErrNotLatestTicket
	}
	if !ticket.identity.consumed.CompareAndSwap(false, true) {
		return cursor, ErrTicketConsumed
	}
	if effects != EffectsConfirmedAbsent {
		return cursor, ErrReleaseNotConfirmed
	}
	return Cursor{next: ticket.number}, nil
}
