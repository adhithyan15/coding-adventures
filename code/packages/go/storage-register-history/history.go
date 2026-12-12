// Package storageregisterhistory finds a sequential single-key replay that
// preserves both observed reads and real-time precedence between operations.
package storageregisterhistory

import (
	"errors"
	"fmt"

	storageclienthistoryorder "github.com/adhithyan15/coding-adventures/code/packages/go/storage-client-history-order"
)

// MaxOperations bounds the number of client operations searched at once.
const MaxOperations = 8

// Value distinguishes an absent key from a present key containing empty bytes.
type Value struct {
	Present bool
	Bytes   string
}

// Kind identifies one operation in a single-key register history.
type Kind uint8

const (
	Get Kind = iota + 1
	Put
	Delete
)

// Operation is one completed client action and its observed interval.
type Operation struct {
	Interval storageclienthistoryorder.Interval
	Kind     Kind
	Value    Value
}

// OperationError identifies a malformed operation and preserves its cause.
type OperationError struct {
	Index int
	Cause error
}

func (failure *OperationError) Error() string {
	return fmt.Sprintf("operation %d: %v", failure.Index, failure.Cause)
}

// Unwrap exposes the exact operation validation cause.
func (failure *OperationError) Unwrap() error { return failure.Cause }

// Result records whether a complete replay exists and its input-index order.
type Result struct {
	Admitted bool
	Order    []int
}

var (
	ErrCapacity = errors.New("history exceeds operation capacity")
	ErrInitial  = errors.New("initial value is not canonical")
	ErrKind     = errors.New("operation kind is unknown")
	ErrValue    = errors.New("operation value is not canonical for its kind")
)

// Check returns the lexicographically first complete sequential replay that
// honors every ended-before-began edge and every completed Get observation.
//
// Refusal validation is ordered: capacity, initial value, all intervals via
// the lower order checker, then operation kind/value by input index.
func Check(initial Value, operations []Operation) (Result, error) {
	if len(operations) > MaxOperations {
		return Result{}, ErrCapacity
	}
	if !initial.Present && initial.Bytes != "" {
		return Result{}, ErrInitial
	}
	intervals := make([]storageclienthistoryorder.Interval, len(operations))
	for index, operation := range operations {
		intervals[index] = operation.Interval
	}
	predecessors, err := storageclienthistoryorder.Predecessors(intervals)
	if err != nil {
		return Result{}, err
	}
	for index, operation := range operations {
		if operation.Kind != Get && operation.Kind != Put && operation.Kind != Delete {
			return Result{}, &OperationError{Index: index, Cause: ErrKind}
		}
		if !validOperationValue(operation) {
			return Result{}, &OperationError{Index: index, Cause: ErrValue}
		}
	}
	if len(operations) == 0 {
		return Result{Admitted: true}, nil
	}

	order := make([]int, 0, len(operations))
	var admittedOrder []int
	var search func(done uint16, current Value) bool
	search = func(done uint16, current Value) bool {
		if len(order) == len(operations) {
			admittedOrder = append([]int(nil), order...)
			return true
		}
		for index, operation := range operations {
			bit := uint16(1) << uint(index)
			if done&bit != 0 || predecessors[index]&^uint64(done) != 0 {
				continue
			}
			next := current
			if operation.Kind == Get {
				if operation.Value != current {
					continue
				}
			} else if operation.Kind == Put {
				next = operation.Value
			} else {
				next = Value{}
			}
			order = append(order, index)
			if search(done|bit, next) {
				return true
			}
			order = order[:len(order)-1]
		}
		return false
	}
	if !search(0, initial) {
		return Result{}, nil
	}
	return Result{Admitted: true, Order: admittedOrder}, nil
}

func validOperationValue(operation Operation) bool {
	switch operation.Kind {
	case Get:
		return operation.Value.Present || operation.Value.Bytes == ""
	case Put:
		return operation.Value.Present
	case Delete:
		return operation.Value == (Value{})
	default:
		return false
	}
}
