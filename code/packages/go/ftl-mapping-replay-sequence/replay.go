// Package ftlmappingreplaysequence admits one durable mapping record at a time.
// It tracks sequence identity only; applying accepted records to page ownership
// is a separate transition.
package ftlmappingreplaysequence

import (
	"errors"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
)

// OutcomeKind describes a successful sequence admission.
type OutcomeKind uint8

const (
	// Accepted means the record is the next sequence and advanced the cursor.
	Accepted OutcomeKind = iota + 1
	// Duplicate means the exact last record was observed again.
	Duplicate
)

// Outcome is nonzero only after successful admission.
type Outcome struct {
	Kind OutcomeKind
}

var (
	// ErrConflict reports a different valid record using the current sequence.
	ErrConflict = errors.New("mapping replay sequence: record conflicts at current sequence")
	// ErrOlder reports a valid record behind the current cursor.
	ErrOlder = errors.New("mapping replay sequence: record is older than cursor")
	// ErrGap reports a valid record that skips the next required sequence.
	ErrGap = errors.New("mapping replay sequence: record skips the next sequence")
)

// Cursor is an immutable observation of the most recently accepted record.
// Its zero value represents an empty stream.
type Cursor struct {
	last    ftlmappingrecord.Record
	hasLast bool
}

// Last returns the last accepted scalar record, if the stream is nonempty.
func (cursor Cursor) Last() (ftlmappingrecord.Record, bool) {
	return cursor.last, cursor.hasLast
}

// Admit validates one durable record and compares its sequence to cursor.
// Codec validation runs first. Every refusal preserves cursor and returns a
// zero Outcome. An exact retry is a successful Duplicate observation.
func Admit(cursor Cursor, record ftlmappingrecord.Record) (Cursor, Outcome, error) {
	if _, err := ftlmappingrecord.Encode(record); err != nil {
		return cursor, Outcome{}, err
	}

	if !cursor.hasLast {
		if record.Sequence != 1 {
			return cursor, Outcome{}, ErrGap
		}
		return Cursor{last: record, hasLast: true}, Outcome{Kind: Accepted}, nil
	}

	switch {
	case record.Sequence == cursor.last.Sequence:
		if record == cursor.last {
			return cursor, Outcome{Kind: Duplicate}, nil
		}
		return cursor, Outcome{}, ErrConflict
	case record.Sequence < cursor.last.Sequence:
		return cursor, Outcome{}, ErrOlder
	case cursor.last.Sequence < ^uint64(0) && record.Sequence == cursor.last.Sequence+1:
		return Cursor{last: record, hasLast: true}, Outcome{Kind: Accepted}, nil
	default:
		// The guarded successor comparison above cannot overflow. Once the
		// cursor is MaxUint64, equal and older ranks have already been handled.
		return cursor, Outcome{}, ErrGap
	}
}
