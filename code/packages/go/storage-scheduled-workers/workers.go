// Package storagescheduledworkers dispatches an admitted replay to one worker
// goroutine per modeled task, in the exact observation order.
package storagescheduledworkers

import (
	"context"
	"errors"
	"fmt"
	"reflect"
	"sync"

	storageschedulereplay "github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-replay"
	storageschedulestate "github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state"
)

// Worker handles one observation for its task. Callbacks should cooperate with
// cancellation and return so Execute can join all worker goroutines.
type Worker func(context.Context, storageschedulereplay.Observation) error

// Report retains the full admitted model and the number of callback successes.
type Report struct {
	Model        storageschedulereplay.Result
	Acknowledged int
}

// WorkerError identifies the first callback refusal by zero-based trace index.
type WorkerError struct {
	Index int
	Cause error
}

var (
	ErrContext = errors.New("non-nil context is required")
	ErrWorkers = errors.New("workers must match task IDs 1 through task count")
)

func (e *WorkerError) Error() string {
	return fmt.Sprintf("worker turn %d: %v", e.Index, e.Cause)
}

// Unwrap preserves the callback's exact error identity.
func (e *WorkerError) Unwrap() error { return e.Cause }

type lane struct {
	jobs chan storageschedulereplay.Observation
	done chan error
}

// Execute first admits the whole schedule, then runs its successful trace. Each
// worker has one dedicated goroutine; callbacks are strictly serialized by the
// dispatcher, and every started goroutine is closed and joined before return.
func Execute(ctx context.Context, start storageschedulestate.State, commands []storageschedulestate.Command, workers []Worker) (Report, error) {
	if nilContext(ctx) {
		return Report{}, ErrContext
	}

	model, modelErr := storageschedulereplay.Replay(start, commands)
	report := Report{Model: model}
	if modelErr != nil {
		return report, modelErr
	}

	tasks := storageschedulestate.Snapshot(start)
	if len(workers) != len(tasks) {
		return report, ErrWorkers
	}
	// The lower snapshot is ordered by ID, so worker index i owns task ID i+1.
	for _, worker := range workers {
		if worker == nil {
			return report, ErrWorkers
		}
	}
	if len(model.Trace) == 0 {
		return report, nil
	}
	if err := ctx.Err(); err != nil {
		return report, err
	}

	lanes := make([]lane, len(workers))
	var joined sync.WaitGroup
	for index, worker := range workers {
		lanes[index] = lane{jobs: make(chan storageschedulereplay.Observation), done: make(chan error, 1)}
		joined.Add(1)
		go func(worker Worker, current lane) {
			defer joined.Done()
			for observation := range current.jobs {
				current.done <- worker(ctx, observation)
			}
		}(worker, lanes[index])
	}
	defer func() {
		for _, current := range lanes {
			close(current.jobs)
		}
		joined.Wait()
	}()

	for index, observation := range model.Trace {
		if err := ctx.Err(); err != nil {
			return report, err
		}
		workerIndex := int(observation.Command.Actor - 1)
		current := lanes[workerIndex]
		current.jobs <- observation
		if err := <-current.done; err != nil {
			return report, &WorkerError{Index: index, Cause: err}
		}
		report.Acknowledged++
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
