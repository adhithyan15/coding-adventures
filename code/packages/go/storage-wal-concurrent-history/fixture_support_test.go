// Package storagewalconcurrenthistory verifies concurrent single-key clients
// against the real checked pager and Ready WAL over durable block devices.
package storagewalconcurrenthistory

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storageclienthistoryorder "github.com/adhithyan15/coding-adventures/code/packages/go/storage-client-history-order"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageregisterhistory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-register-history"
)

const (
	registerPageBytes   = 8
	maximumValueBytes   = registerPageBytes - 2
	walReservationPages = 48
)

var (
	errRegisterPageWidth = errors.New("register image has an invalid page width")
	errRegisterEncoding  = errors.New("register image is not canonical")
)

type layouts struct {
	log        storagepagelayout.Layout
	data       storagepagelayout.Layout
	checkpoint storagepagelayout.Layout
}

func makeLayouts(geometry blockdevicecontract.Geometry) layouts {
	return layouts{
		log:        storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: walReservationPages, BlocksPerPage: 7},
		data:       storagepagelayout.Layout{Geometry: geometry, FirstBlock: walReservationPages * 7, PageCount: 1, BlocksPerPage: 1},
		checkpoint: storagepagelayout.Layout{Geometry: geometry, FirstBlock: walReservationPages*7 + 1, PageCount: 2, BlocksPerPage: 5},
	}
}

func encodeRegisterValue(value storageregisterhistory.Value) ([]byte, error) {
	page := make([]byte, registerPageBytes)
	if !value.Present {
		if value.Bytes != "" {
			return nil, errRegisterEncoding
		}
		return page, nil
	}
	if len(value.Bytes) > maximumValueBytes {
		return nil, errRegisterEncoding
	}
	page[0] = 1
	page[1] = byte(len(value.Bytes))
	copy(page[2:], value.Bytes)
	return page, nil
}

func decodeRegisterValue(page []byte) (storageregisterhistory.Value, error) {
	if len(page) != registerPageBytes {
		return storageregisterhistory.Value{}, errRegisterPageWidth
	}
	if page[0] == 0 {
		for _, value := range page {
			if value != 0 {
				return storageregisterhistory.Value{}, errRegisterEncoding
			}
		}
		return storageregisterhistory.Value{}, nil
	}
	if page[0] != 1 || int(page[1]) > maximumValueBytes {
		return storageregisterhistory.Value{}, errRegisterEncoding
	}
	length := int(page[1])
	for _, value := range page[2+length:] {
		if value != 0 {
			return storageregisterhistory.Value{}, errRegisterEncoding
		}
	}
	return storageregisterhistory.Value{Present: true, Bytes: string(page[2 : 2+length])}, nil
}

func recordOperation(operations []storageregisterhistory.Operation, index int, operation storageregisterhistory.Operation) {
	operations[index] = operation
}

func replayWitness(initial storageregisterhistory.Value, operations []storageregisterhistory.Operation, order []int) (storageregisterhistory.Value, error) {
	if len(order) != len(operations) {
		return storageregisterhistory.Value{}, errors.New("history witness has the wrong operation count")
	}
	used := make([]bool, len(operations))
	current := initial
	for _, index := range order {
		if index < 0 || index >= len(operations) || used[index] {
			return storageregisterhistory.Value{}, errors.New("history witness repeats or misaddresses an operation")
		}
		operation := operations[index]
		for predecessor, candidate := range operations {
			if candidate.Interval.End < operation.Interval.Begin && !used[predecessor] {
				return storageregisterhistory.Value{}, errors.New("history witness violates an observed real-time edge")
			}
		}
		switch operation.Kind {
		case storageregisterhistory.Get:
			if operation.Value != current {
				return storageregisterhistory.Value{}, errors.New("history witness contains a stale successful read")
			}
		case storageregisterhistory.Put:
			current = operation.Value
		case storageregisterhistory.Delete:
			current = storageregisterhistory.Value{}
		default:
			return storageregisterhistory.Value{}, errors.New("history witness contains an unknown operation")
		}
		used[index] = true
	}
	return current, nil
}

func checkCompleteHistory(initial storageregisterhistory.Value, operations []storageregisterhistory.Operation) (storageregisterhistory.Result, error) {
	return storageregisterhistory.Check(initial, operations)
}

func predecessorMasks(operations []storageregisterhistory.Operation) ([]uint64, error) {
	intervals := make([]storageclienthistoryorder.Interval, len(operations))
	for index, operation := range operations {
		intervals[index] = operation.Interval
	}
	return storageclienthistoryorder.Predecessors(intervals)
}
