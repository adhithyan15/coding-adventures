// Package storageclienthistoryorder derives predecessor constraints from
// completed client intervals without imposing an order on overlapping work.
package storageclienthistoryorder

import (
	"errors"
	"strconv"
)

// MaxOperations bounds history size and fits every predecessor in one mask.
const MaxOperations = 64

const maxSafeRank uint64 = 9_007_199_254_740_991

// Interval records the observed begin and completion ranks of one operation.
type Interval struct {
	Begin uint64
	End   uint64
}

// IntervalError identifies an invalid operation and preserves its cause.
type IntervalError struct {
	Index int
	Cause error
}

func (failure *IntervalError) Error() string {
	return "operation interval " + strconv.Itoa(failure.Index) + ": " + failure.Cause.Error()
}

// Unwrap exposes the exact interval validation cause.
func (failure *IntervalError) Unwrap() error { return failure.Cause }

var (
	ErrCapacity       = errors.New("history exceeds operation capacity")
	ErrBegin          = errors.New("begin rank is outside the supported range")
	ErrEnd            = errors.New("end rank is outside the supported range")
	ErrInterval       = errors.New("begin rank must precede end rank")
	ErrDuplicateEvent = errors.New("event rank is already used")
)

// Predecessors validates a completed history and returns, for each operation
// in input order, the bits for every operation that ended before it began.
//
// Validation proceeds by interval index: begin range, end range, interval
// order, then uniqueness of both event ranks against prior intervals.
func Predecessors(intervals []Interval) ([]uint64, error) {
	if len(intervals) > MaxOperations {
		return nil, ErrCapacity
	}
	if len(intervals) == 0 {
		return nil, nil
	}
	seen := make(map[uint64]struct{}, len(intervals)*2)
	for index, interval := range intervals {
		if interval.Begin == 0 || interval.Begin > maxSafeRank {
			return nil, &IntervalError{Index: index, Cause: ErrBegin}
		}
		if interval.End == 0 || interval.End > maxSafeRank {
			return nil, &IntervalError{Index: index, Cause: ErrEnd}
		}
		if interval.Begin >= interval.End {
			return nil, &IntervalError{Index: index, Cause: ErrInterval}
		}
		if _, exists := seen[interval.Begin]; exists {
			return nil, &IntervalError{Index: index, Cause: ErrDuplicateEvent}
		}
		if _, exists := seen[interval.End]; exists {
			return nil, &IntervalError{Index: index, Cause: ErrDuplicateEvent}
		}
		seen[interval.Begin] = struct{}{}
		seen[interval.End] = struct{}{}
	}
	masks := make([]uint64, len(intervals))
	for index, interval := range intervals {
		for predecessor, candidate := range intervals {
			if candidate.End < interval.Begin {
				masks[index] |= uint64(1) << uint(predecessor)
			}
		}
	}
	return masks, nil
}
