// Package hddreadworkload schedules one bounded batch of reads on a timed HDD.
package hddreadworkload

import (
	"errors"
	"fmt"

	hdddispatchselection "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-dispatch-selection"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddseektiming "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing"
	hddtimedmedia "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-timed-media"
	storageioqueuestate "github.com/adhithyan15/coding-adventures/code/packages/go/storage-io-queue-state"
)

// Request identifies one queued block read.
type Request struct {
	ID    uint64
	Block int64
}

// Service records the selected request, its arrival wait, and actual applied
// HDD timing.
type Service struct {
	Request Request
	Wait    uint64
	Timing  hddseektiming.Result
}

// Report is the completed service prefix and the medium's final position.
type Report struct {
	Serviced []Service
	Final    hddseektiming.State
}

// RequestError identifies the first request that failed arrival-order
// preflight while preserving its exact lower cause.
type RequestError struct {
	Index int
	Cause error
}

func (failure *RequestError) Error() string {
	return fmt.Sprintf("request %d: %v", failure.Index, failure.Cause)
}

// Unwrap preserves the exact request-validation error.
func (failure *RequestError) Unwrap() error { return failure.Cause }

// ErrWorkloadSize reports a batch larger than the bounded queue capacity.
var ErrWorkloadSize = errors.New("HDD read workload exceeds queue capacity")

// Run preflights a whole batch, then applies one selected read at a time.
// Preflight is policy, batch size, geometry, then each request's ID and block.
func Run(geometry hddgeometry.Geometry, policy hdddispatchselection.Policy, requests []Request) (Report, error) {
	if policy != hdddispatchselection.FIFO && policy != hdddispatchselection.ShortestService {
		return Report{}, hdddispatchselection.ErrPolicy
	}
	if len(requests) > storageioqueuestate.MaxDepth {
		return Report{}, ErrWorkloadSize
	}
	if _, err := geometry.BlockGeometry(); err != nil {
		return Report{}, err
	}
	if len(requests) == 0 {
		return Report{}, nil
	}

	queue, err := storageioqueuestate.New(storageioqueuestate.MaxDepth)
	if err != nil {
		return Report{}, err
	}
	requestByID := make(map[uint64]Request, len(requests))
	for index, request := range requests {
		queue, err = storageioqueuestate.Submit(queue, request.ID)
		if err != nil {
			return Report{}, &RequestError{Index: index, Cause: err}
		}
		if _, err := geometry.Locate(request.Block); err != nil {
			return Report{}, &RequestError{Index: index, Cause: err}
		}
		requestByID[request.ID] = request
	}

	medium, err := hddtimedmedia.New(geometry)
	if err != nil {
		return Report{}, err
	}
	serviced := make([]Service, 0, len(requests))
	final := hddseektiming.State{}
	partial := func(cause error) (Report, error) {
		return Report{Serviced: serviced, Final: final}, cause
	}
	for len(serviced) < len(requests) {
		current, err := medium.Position()
		if err != nil {
			return partial(err)
		}
		pending, err := storageioqueuestate.Snapshot(queue)
		if err != nil {
			return partial(err)
		}
		blocks := make([]int64, len(pending.Pending))
		for index, id := range pending.Pending {
			request, found := requestByID[id]
			if !found {
				return partial(storageioqueuestate.ErrState)
			}
			blocks[index] = request.Block
		}
		decision, err := hdddispatchselection.Choose(geometry, current, policy, blocks)
		if err != nil {
			return partial(err)
		}
		var selectedID uint64
		queue, selectedID, err = storageioqueuestate.DispatchAt(queue, decision.Index)
		if err != nil {
			return partial(err)
		}
		request, found := requestByID[selectedID]
		if !found || request.Block != decision.Block {
			return partial(storageioqueuestate.ErrState)
		}
		read, err := medium.ReadSector(decision.Block)
		if err != nil {
			return partial(err)
		}
		final = read.Timing.End
		queue, err = storageioqueuestate.Complete(queue, selectedID)
		if err != nil {
			return partial(err)
		}
		serviced = append(serviced, Service{Request: request, Wait: current.Tick, Timing: read.Timing})
	}
	return Report{Serviced: serviced, Final: final}, nil
}
