// Package storageleveldbversionscalars accumulates the scalar counters used
// by LevelDB 1.23 VersionSet recovery.
package storageleveldbversionscalars

import (
	"errors"

	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

var (
	ErrUnconfigured          = errors.New("LevelDB VersionSet scalars: unconfigured accumulator")
	ErrComparatorMismatch    = errors.New("LevelDB VersionSet scalars: comparator mismatch")
	ErrMissingNextFileNumber = errors.New("LevelDB VersionSet scalars: missing next file number")
	ErrMissingLogNumber      = errors.New("LevelDB VersionSet scalars: missing log number")
	ErrMissingLastSequence   = errors.New("LevelDB VersionSet scalars: missing last sequence")
)

// Counters holds the raw unsigned scalar values recovered from a manifest.
type Counters struct {
	NextFileNumber uint64
	LogNumber      uint64
	PrevLogNumber  uint64
	LastSequence   uint64
}

// Accumulator is immutable scalar recovery state. Value copies can be advanced
// independently to form branches.
type Accumulator struct {
	configured         bool
	expectedComparator string
	counters           Counters
	hasNextFileNumber  bool
	hasLogNumber       bool
	hasLastSequence    bool
}

// New creates a configured zero-history accumulator for comparatorName.
func New(comparatorName string) Accumulator {
	return Accumulator{configured: true, expectedComparator: comparatorName}
}

// Apply returns the next immutable state. A comparator mismatch leaves the
// original accumulator unchanged.
func (accumulator Accumulator) Apply(edit storageleveldbversionedit.Edit) (Accumulator, error) {
	if !accumulator.configured {
		return accumulator, ErrUnconfigured
	}
	if edit.Comparator.Present && string(edit.Comparator.Value) != accumulator.expectedComparator {
		return accumulator, ErrComparatorMismatch
	}
	if edit.NextFileNumber.Present {
		accumulator.counters.NextFileNumber = edit.NextFileNumber.Value
		accumulator.hasNextFileNumber = true
	}
	if edit.LogNumber.Present {
		accumulator.counters.LogNumber = edit.LogNumber.Value
		accumulator.hasLogNumber = true
	}
	if edit.PrevLogNumber.Present {
		accumulator.counters.PrevLogNumber = edit.PrevLogNumber.Value
	}
	if edit.LastSequence.Present {
		accumulator.counters.LastSequence = edit.LastSequence.Value
		accumulator.hasLastSequence = true
	}
	return accumulator, nil
}

// Finish returns the recovered counters if all required fields appeared.
// It does not consume or modify the accumulator.
func (accumulator Accumulator) Finish() (Counters, error) {
	if !accumulator.configured {
		return Counters{}, ErrUnconfigured
	}
	if !accumulator.hasNextFileNumber {
		return Counters{}, ErrMissingNextFileNumber
	}
	if !accumulator.hasLogNumber {
		return Counters{}, ErrMissingLogNumber
	}
	if !accumulator.hasLastSequence {
		return Counters{}, ErrMissingLastSequence
	}
	return accumulator.counters, nil
}
