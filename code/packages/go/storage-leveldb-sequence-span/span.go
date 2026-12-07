// Package storageleveldbsequencespan checks one LevelDB WAL record's
// operation sequence range without retaining or applying its operations.
package storageleveldbsequencespan

import (
	"errors"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
)

var (
	ErrFirstSequence = errors.New("LevelDB sequence span: first sequence out of range")
	ErrSequenceSpan  = errors.New("LevelDB sequence span: operation range exceeds maximum")
)

// Span is the inclusive sequence interval occupied by a nonempty batch.
// Present is false for an empty batch, which advances no sequence.
type Span struct {
	First   uint64
	Last    uint64
	Present bool
}

// Admit qualifies the inclusive sequence span of operations starting at first.
// Empty batches return an absent span. Nonempty spans are checked against the
// sequence width used by LevelDB internal keys.
func Admit(first uint64, operations uint64) (Span, error) {
	if first > storageleveldbinternalkey.MaxSequence {
		return Span{}, ErrFirstSequence
	}
	if operations == 0 {
		return Span{}, nil
	}
	additional := operations - 1
	if additional > storageleveldbinternalkey.MaxSequence-first {
		return Span{}, ErrSequenceSpan
	}
	return Span{First: first, Last: first + additional, Present: true}, nil
}
