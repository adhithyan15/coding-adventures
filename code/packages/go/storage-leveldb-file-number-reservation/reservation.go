// Package storageleveldbfilenumberreservation provides a pure, immutable cursor for
// reserving LevelDB file numbers. It does not persist reservations or perform
// filesystem operations; its owner must serialize updates and publish the
// successor cursor at the correct durability boundary.
package storageleveldbfilenumberreservation

import (
	"errors"
	"fmt"
	"math"
)

// ErrInvalidCursor reports a zero next-file number. LevelDB file numbers are
// positive; a persisted zero is advanced to one by Recover instead.
var ErrInvalidCursor = errors.New("leveldb file-number cursor must be positive")

// ErrExhausted reports that no representable successor cursor remains. The
// maximum uint64 file number is intentionally never allocated because doing so
// would wrap the next-file cursor.
var ErrExhausted = errors.New("leveldb file-number space exhausted")

// Cursor is an immutable next-file cursor. Its zero value is invalid. Copying
// a Cursor is safe; Reserve returns a new cursor and never mutates its input.
type Cursor struct {
	next uint64
}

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
