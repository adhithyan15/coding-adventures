// Package storageparallelworkers runs one bounded callback batch concurrently
// behind a shared start gate and reports outcomes in input order.
package storageparallelworkers

import (
	"context"
	"errors"
	"fmt"
	"reflect"
	"sync"

	storageschedulestate "github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state"
)

// Worker is one independently scheduled callback in a concurrent batch.
type Worker func(context.Context) error

// Report retains every worker result in its original input order.
type Report struct {
	Outcomes []error
}

// WorkerError identifies the first non-nil outcome by input index.
type WorkerError struct {
	Index int
	Cause error
}

var (
	ErrContext = errors.New("non-nil context is required")
	ErrWorkers = errors.New("worker batch must contain 1 through 64 non-nil callbacks")
)

// Error formats the selected input-position failure.
func (e *WorkerError) Error() string {
	return fmt.Sprintf("worker %d: %v", e.Index, e.Cause)
}

// Unwrap exposes the exact callback error.
func (e *WorkerError) Unwrap() error { return e.Cause }

// Execute starts one goroutine per worker at a common gate. All callbacks run
// once after launch, even when a peer returns an error; callers synchronize any
// data shared between callbacks.
func Execute(ctx context.Context, workers []Worker) (Report, error) {
	if nilContext(ctx) {
		return Report{}, ErrContext
	}
	if len(workers) == 0 || len(workers) > storageschedulestate.MaxTasks {
		return Report{}, ErrWorkers
	}
	for _, worker := range workers {
		if worker == nil {
			return Report{}, ErrWorkers
		}
	}
	if err := ctx.Err(); err != nil {
		return Report{}, err
	}

	ready := make(chan struct{}, len(workers))
	gate := make(chan struct{})
	outcomes := make([]error, len(workers))
	var run bool
	var joined sync.WaitGroup
	joined.Add(len(workers))
	for index, worker := range workers {
		go func(index int, worker Worker) {
			defer joined.Done()
			ready <- struct{}{}
			<-gate
			if run {
				outcomes[index] = worker(ctx)
			}
		}(index, worker)
	}
	for range workers {
		<-ready
	}
	if err := ctx.Err(); err != nil {
		close(gate)
		joined.Wait()
		return Report{}, err
	}
	run = true
	close(gate)
	joined.Wait()

	report := Report{Outcomes: outcomes}
	for index, cause := range outcomes {
		if cause != nil {
			return report, &WorkerError{Index: index, Cause: cause}
		}
	}
	return report, nil
}

func nilContext(ctx context.Context) bool {
	if ctx == nil {
		return true
	}
	value := reflect.ValueOf(ctx)
	switch value.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return value.IsNil()
	default:
		return false
	}
}
