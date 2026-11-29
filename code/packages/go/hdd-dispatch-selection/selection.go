// Package hdddispatchselection compares arrival-order and shortest-service
// selection without changing device state.
package hdddispatchselection

import (
	"errors"
	"fmt"

	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddseektiming "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing"
	storageioqueuestate "github.com/adhithyan15/coding-adventures/code/packages/go/storage-io-queue-state"
)

// Policy selects FIFO arrival order or least full service time.
type Policy uint8

const (
	FIFO Policy = iota + 1
	ShortestService
)

// Decision identifies the chosen pending request and its exact timing plan.
type Decision struct {
	Index  int
	Block  int64
	Timing hddseektiming.Result
}

// CandidateError identifies the first invalid block in pending order.
type CandidateError struct {
	Index int
	Cause error
}

func (failure *CandidateError) Error() string {
	return fmt.Sprintf("pending candidate %d: %v", failure.Index, failure.Cause)
}

// Unwrap preserves the exact block-location error.
func (failure *CandidateError) Unwrap() error { return failure.Cause }

var (
	ErrPolicy        = errors.New("HDD dispatch policy is unknown")
	ErrPending       = errors.New("pending request count is outside 1..64")
	ErrClockOverflow = hddseektiming.ErrClockOverflow
)

// Choose selects one request without changing the pending slice or media.
// Policy, count, geometry, and each candidate are validated in that order.
func Choose(geometry hddgeometry.Geometry, current hddseektiming.State, policy Policy, blocks []int64) (Decision, error) {
	if policy != FIFO && policy != ShortestService {
		return Decision{}, ErrPolicy
	}
	if len(blocks) < 1 || len(blocks) > storageioqueuestate.MaxDepth {
		return Decision{}, ErrPending
	}
	if _, err := geometry.BlockGeometry(); err != nil {
		return Decision{}, err
	}
	for index, block := range blocks {
		if _, err := geometry.Locate(block); err != nil {
			return Decision{}, &CandidateError{Index: index, Cause: err}
		}
	}
	if policy == FIFO {
		plan, err := hddseektiming.Plan(geometry, current, blocks[0])
		if err != nil {
			return Decision{}, err
		}
		return Decision{Index: 0, Block: blocks[0], Timing: plan}, nil
	}

	var selected Decision
	found := false
	for index, block := range blocks {
		plan, err := hddseektiming.Plan(geometry, current, block)
		if err == hddseektiming.ErrClockOverflow {
			continue
		}
		if err != nil {
			return Decision{}, err
		}
		if !found || plan.TotalTicks < selected.Timing.TotalTicks {
			selected = Decision{Index: index, Block: block, Timing: plan}
			found = true
		}
	}
	if !found {
		return Decision{}, ErrClockOverflow
	}
	return selected, nil
}
