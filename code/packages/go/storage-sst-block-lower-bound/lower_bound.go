// Package storagesstblocklowerbound locates a checked restart-block candidate
// while validating every decoded key under a caller-selected comparator.
package storagesstblocklowerbound

import (
	"errors"

	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

var (
	ErrMissingComparator = errors.New("SST block lower bound: comparator is nil")
	ErrUnopenedBlock     = errors.New("SST block lower bound: block is not open")
	ErrInvalidOrder      = errors.New("SST block lower bound: comparator is not reflexive")
	ErrKeyOrder          = errors.New("SST block lower bound: keys are not strictly increasing")
)

// Comparator defines the stable strict total order for block keys and queries.
// It treats inputs as read-only and may return a typed key decoding error.
type Comparator func(left, right []byte) (int, error)

// LowerBound returns the first entry whose key compares greater than or equal
// to target. It validates the entire checked cursor before exposing a
// candidate. Comparator failures and order refusals return a zero entry and
// false.
func LowerBound(block storagesstrestartblock.Block, target []byte, compare Comparator) (storagesstrestartblock.Entry, bool, error) {
	if compare == nil {
		return storagesstrestartblock.Entry{}, false, ErrMissingComparator
	}
	if block.RestartCount() == 0 {
		return storagesstrestartblock.Entry{}, false, ErrUnopenedBlock
	}
	order, err := compare(target, target)
	if err != nil {
		return storagesstrestartblock.Entry{}, false, err
	}
	if order != 0 {
		return storagesstrestartblock.Entry{}, false, ErrInvalidOrder
	}
	cursor := block.Cursor()
	var previous []byte
	hasPrevious := false
	var candidate storagesstrestartblock.Entry
	found := false
	for {
		entry, ok := cursor.Next()
		if !ok {
			break
		}
		order, err = compare(entry.Key, entry.Key)
		if err != nil {
			return storagesstrestartblock.Entry{}, false, err
		}
		if order != 0 {
			return storagesstrestartblock.Entry{}, false, ErrInvalidOrder
		}
		if hasPrevious {
			order, err = compare(previous, entry.Key)
			if err != nil {
				return storagesstrestartblock.Entry{}, false, err
			}
			if order >= 0 {
				return storagesstrestartblock.Entry{}, false, ErrKeyOrder
			}
		}
		if !found {
			order, err = compare(entry.Key, target)
			if err != nil {
				return storagesstrestartblock.Entry{}, false, err
			}
			if order >= 0 {
				candidate = entry
				found = true
			}
		}
		previous = entry.Key
		hasPrevious = true
	}
	return candidate, found, nil
}
