// Package storagesstblocklowerbound exposes checked restart-block key bounds
// and lower-bound candidates under a caller-selected comparator.
package storagesstblocklowerbound

import (
	"bytes"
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

// Bounds contains the first and last keys in a checked block's comparator
// order. Both slices are detached, including for a singleton block.
type Bounds struct {
	First []byte
	Last  []byte
}

// KeyBounds validates the full checked cursor and returns its first and last
// ordered keys. An empty block returns zero Bounds and false.
func KeyBounds(block storagesstrestartblock.Block, compare Comparator) (Bounds, bool, error) {
	if err := admitBlock(block, compare); err != nil {
		return Bounds{}, false, err
	}
	var first, last []byte
	count := 0
	if err := scanKeys(block, compare, func(entry storagesstrestartblock.Entry) error {
		if count == 0 {
			first = entry.Key
		}
		last = entry.Key
		count++
		return nil
	}); err != nil {
		return Bounds{}, false, err
	}
	if count == 0 {
		return Bounds{}, false, nil
	}
	if count == 1 {
		first = bytes.Clone(first)
	}
	return Bounds{First: first, Last: last}, true, nil
}

// LowerBound returns the first entry whose key compares greater than or equal
// to target. It validates the entire checked cursor before exposing a
// candidate. Comparator failures and order refusals return a zero entry and
// false.
func LowerBound(block storagesstrestartblock.Block, target []byte, compare Comparator) (storagesstrestartblock.Entry, bool, error) {
	if err := admitBlock(block, compare); err != nil {
		return storagesstrestartblock.Entry{}, false, err
	}
	order, err := compare(target, target)
	if err != nil {
		return storagesstrestartblock.Entry{}, false, err
	}
	if order != 0 {
		return storagesstrestartblock.Entry{}, false, ErrInvalidOrder
	}
	var candidate storagesstrestartblock.Entry
	found := false
	err = scanKeys(block, compare, func(entry storagesstrestartblock.Entry) error {
		if found {
			return nil
		}
		order, err := compare(entry.Key, target)
		if err != nil {
			return err
		}
		if order >= 0 {
			candidate = entry
			found = true
		}
		return nil
	})
	if err != nil {
		return storagesstrestartblock.Entry{}, false, err
	}
	return candidate, found, nil
}

func admitBlock(block storagesstrestartblock.Block, compare Comparator) error {
	if compare == nil {
		return ErrMissingComparator
	}
	if block.RestartCount() == 0 {
		return ErrUnopenedBlock
	}
	return nil
}

func scanKeys(block storagesstrestartblock.Block, compare Comparator, visit func(storagesstrestartblock.Entry) error) error {
	cursor := block.Cursor()
	var previous []byte
	hasPrevious := false
	for {
		entry, ok := cursor.Next()
		if !ok {
			return nil
		}
		order, err := compare(entry.Key, entry.Key)
		if err != nil {
			return err
		}
		if order != 0 {
			return ErrInvalidOrder
		}
		if hasPrevious {
			order, err = compare(previous, entry.Key)
			if err != nil {
				return err
			}
			if order >= 0 {
				return ErrKeyOrder
			}
		}
		if err := visit(entry); err != nil {
			return err
		}
		previous = entry.Key
		hasPrevious = true
	}
}
