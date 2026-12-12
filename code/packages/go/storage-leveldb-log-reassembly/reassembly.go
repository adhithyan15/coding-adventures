// Package storageleveldblogreassembly assembles bounded LevelDB logical records.
package storageleveldblogreassembly

import (
	"errors"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

var (
	ErrNegativeLimit  = errors.New("LevelDB log reassembly: negative record limit")
	ErrInvalidType    = errors.New("LevelDB log reassembly: invalid physical fragment type")
	ErrSequence       = errors.New("LevelDB log reassembly: invalid fragment sequence")
	ErrRecordTooLarge = errors.New("LevelDB log reassembly: record exceeds configured limit")
)

// Fragment is the checked lower package's physical fragment value.
type Fragment = storageleveldblogfragment.Fragment

// Assembler owns one pending logical record and its maximum permitted size.
// Its zero value is ready to assemble empty records with a zero-byte limit.
// The caller must serialize access and must not copy an assembler after first use.
type Assembler struct {
	limit   int
	pending []byte
	active  bool
}

// New creates an assembler without reserving memory for the configured limit.
func New(maxRecordBytes int) (Assembler, error) {
	if maxRecordBytes < 0 {
		return Assembler{}, ErrNegativeLimit
	}
	return Assembler{limit: maxRecordBytes}, nil
}

// Accept applies one validated physical fragment. Rejected fragments leave
// the pending record unchanged. Completed records are detached from future
// assembler state and from the fragment payload supplied by the caller.
func (assembler *Assembler) Accept(fragment Fragment) ([]byte, bool, error) {
	if assembler == nil {
		return nil, false, ErrSequence
	}
	switch fragment.Type {
	case storageleveldblogfragment.Full, storageleveldblogfragment.First:
		if assembler.active {
			return nil, false, ErrSequence
		}
	case storageleveldblogfragment.Middle, storageleveldblogfragment.Last:
		if !assembler.active {
			return nil, false, ErrSequence
		}
	default:
		return nil, false, ErrInvalidType
	}

	if len(fragment.Payload) > assembler.limit-len(assembler.pending) {
		return nil, false, ErrRecordTooLarge
	}

	if fragment.Type == storageleveldblogfragment.Full {
		record := make([]byte, len(fragment.Payload))
		copy(record, fragment.Payload)
		return record, true, nil
	}

	assembler.pending = append(assembler.pending, fragment.Payload...)
	if fragment.Type != storageleveldblogfragment.Last {
		assembler.active = true
		return nil, false, nil
	}
	record := assembler.pending
	if record == nil {
		record = make([]byte, 0)
	}
	assembler.pending = nil
	assembler.active = false
	return record, true, nil
}

// Pending reports the bytes held in an incomplete FIRST...LAST chain.
func (assembler *Assembler) Pending() (byteCount int, pending bool) {
	if assembler == nil {
		return 0, false
	}
	return len(assembler.pending), assembler.active
}

// Reset abandons a pending chain while preserving the configured limit.
func (assembler *Assembler) Reset() {
	if assembler == nil {
		return
	}
	assembler.pending = nil
	assembler.active = false
}
