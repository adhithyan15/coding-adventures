// Package storagesstindexsearch admits an immutable ordered separator list
// and finds comparator-defined lower bounds without interpreting key bytes.
package storagesstindexsearch

import (
	"bytes"
	"errors"
)

const (
	MaxKeys     = 16_384
	MaxKeyBytes = 1_048_576
)

var (
	ErrMissingComparator = errors.New("SST index search: comparator is nil")
	ErrTooManyKeys       = errors.New("SST index search: key count exceeds 16,384")
	ErrTooManyKeyBytes   = errors.New("SST index search: total key bytes exceed 1,048,576")
	ErrUnorderedKeys     = errors.New("SST index search: separators are not strictly increasing")
	ErrInvalidOrder      = errors.New("SST index search: comparator is not reflexive")
)

// Comparator defines the stable strict total order used by an index. It must
// treat both arguments as read-only and support concurrent calls if the index
// is queried concurrently. A nonzero comparison of a key with itself is
// rejected as ErrInvalidOrder.
type Comparator func(left, right []byte) (int, error)

// Index owns detached separator keys and retains the comparator for queries.
// Its zero value is invalid and returns ErrMissingComparator.
type Index struct {
	keys       [][]byte
	comparator Comparator
}

// New checks profile bounds before comparison or copying, admits every key
// through a reflexive comparator, and requires strict order between neighbors.
// Comparator errors are returned unchanged and a refusal returns a zero Index.
func New(keys [][]byte, comparator Comparator) (Index, error) {
	if comparator == nil {
		return Index{}, ErrMissingComparator
	}
	if len(keys) > MaxKeys {
		return Index{}, ErrTooManyKeys
	}
	totalBytes := uint64(0)
	for _, key := range keys {
		keyBytes := uint64(len(key))
		if keyBytes > MaxKeyBytes-totalBytes {
			return Index{}, ErrTooManyKeyBytes
		}
		totalBytes += keyBytes
	}
	for i, key := range keys {
		order, err := comparator(key, key)
		if err != nil {
			return Index{}, err
		}
		if order != 0 {
			return Index{}, ErrInvalidOrder
		}
		if i > 0 {
			order, err = comparator(keys[i-1], key)
			if err != nil {
				return Index{}, err
			}
			if order >= 0 {
				return Index{}, ErrUnorderedKeys
			}
		}
	}
	owned := make([][]byte, len(keys))
	for i, key := range keys {
		owned[i] = bytes.Clone(key)
	}
	return Index{keys: owned, comparator: comparator}, nil
}

// LowerBound returns the first separator that compares greater than or equal
// to target. A query after the final separator returns (Len(), false, nil).
// It validates comparator(target,target) even for an empty index and preserves
// all comparator errors without retaining target bytes.
func (index Index) LowerBound(target []byte) (int, bool, error) {
	if index.comparator == nil {
		return 0, false, ErrMissingComparator
	}
	order, err := index.comparator(target, target)
	if err != nil {
		return 0, false, err
	}
	if order != 0 {
		return 0, false, ErrInvalidOrder
	}
	low, high := 0, len(index.keys)
	for low < high {
		middle := low + (high-low)/2
		order, err := index.comparator(index.keys[middle], target)
		if err != nil {
			return 0, false, err
		}
		if order < 0 {
			low = middle + 1
		} else {
			high = middle
		}
	}
	return low, low < len(index.keys), nil
}

// Len reports the number of owned separators.
func (index Index) Len() int { return len(index.keys) }
