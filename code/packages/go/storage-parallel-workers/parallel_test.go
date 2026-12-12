package storageparallelworkers

import (
	"context"
	"errors"
	"reflect"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	storageschedulestate "github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state"
)

type typedNilContext struct{}

func (*typedNilContext) Deadline() (time.Time, bool) { return time.Time{}, false }
func (*typedNilContext) Done() <-chan struct{}       { return nil }
func (*typedNilContext) Err() error                  { return nil }
func (*typedNilContext) Value(any) any               { return nil }

type heldErrContext struct {
	context.Context
	calls   atomic.Int32
	entered chan struct{}
	release chan struct{}
}

func (c *heldErrContext) Err() error {
	if c.calls.Add(1) == 2 {
		close(c.entered)
		<-c.release
	}
	return c.Context.Err()
}

func await[T any](t *testing.T, ch <-chan T) T {
	t.Helper()
	select {
	case value := <-ch:
		return value
	case <-time.After(5 * time.Second):
		t.Fatal("timed out waiting for channel event")
		var zero T
		return zero
	}
}

func TestWorkersOverlapAtSharedGate(t *testing.T) {
	const count = 4
	started := make(chan int, count)
	release := make(chan struct{})
	workers := make([]Worker, count)
	for i := range workers {
		id := i
		workers[i] = func(context.Context) error {
			started <- id
			<-release
			return nil
		}
	}
	type execution struct {
		report Report
		err    error
	}
	done := make(chan execution, 1)
	go func() {
		report, err := Execute(context.Background(), workers)
		done <- execution{report: report, err: err}
	}()
	seen := make(map[int]bool, count)
	for range count {
		select {
		case id := <-started:
			if seen[id] {
				close(release)
				<-done
				t.Fatalf("worker %d started twice", id)
			}
			seen[id] = true
		case <-time.After(5 * time.Second):
			close(release)
			<-done
			t.Fatal("callbacks did not overlap behind the shared gate")
		}
	}
	close(release)
	result := await(t, done)
	if result.err != nil || result.report.Outcomes == nil || len(result.report.Outcomes) != count {
		t.Fatalf("execution=(%+v,%v)", result.report, result.err)
	}
	for i, outcome := range result.report.Outcomes {
		if outcome != nil || !seen[i] {
			t.Fatalf("worker %d outcome=%v started=%v", i, outcome, seen[i])
		}
	}
}

func TestExecuteValidatesContextWorkersAndCancellationInOrder(t *testing.T) {
	var calls atomic.Int32
	worker := Worker(func(context.Context) error { calls.Add(1); return nil })
	cancelled, cancel := context.WithCancel(context.Background())
	cancel()
	cases := []struct {
		name    string
		ctx     context.Context
		workers []Worker
		want    error
	}{
		{"nil-context-first", nil, nil, ErrContext},
		{"typed-nil-context-first", (*typedNilContext)(nil), nil, ErrContext},
		{"empty-batch", context.Background(), nil, ErrWorkers},
		{"count-before-canceled-context", cancelled, []Worker{nil}, ErrWorkers},
		{"canceled-context", cancelled, []Worker{worker}, context.Canceled},
	}
	for _, item := range cases {
		t.Run(item.name, func(t *testing.T) {
			before := calls.Load()
			report, err := Execute(item.ctx, item.workers)
			if err != item.want || !reflect.DeepEqual(report, Report{}) || calls.Load() != before {
				t.Fatalf("Execute result/error=(%+v,%v), callbacks=%d want=%v", report, err, calls.Load()-before, item.want)
			}
		})
	}

	many := make([]Worker, storageschedulestate.MaxTasks)
	for i := range many {
		many[i] = worker
	}
	if report, err := Execute(context.Background(), many); err != nil || len(report.Outcomes) != storageschedulestate.MaxTasks || calls.Load() != storageschedulestate.MaxTasks {
		t.Fatalf("maximum worker count report/error=(%+v,%v) calls=%d", report, err, calls.Load())
	}
	tooMany := append(many, worker)
	before := calls.Load()
	if report, err := Execute(context.Background(), tooMany); err != ErrWorkers || !reflect.DeepEqual(report, Report{}) || calls.Load() != before {
		t.Fatalf("oversize worker batch result/error=(%+v,%v)", report, err)
	}
}

func TestExecuteCancellationAtGateJoinsWithoutCallingWorkers(t *testing.T) {
	base, cancel := context.WithCancel(context.Background())
	ctx := &heldErrContext{Context: base, entered: make(chan struct{}), release: make(chan struct{})}
	var calls atomic.Int32
	workers := make([]Worker, 8)
	for i := range workers {
		workers[i] = func(context.Context) error { calls.Add(1); return nil }
	}
	type execution struct {
		report Report
		err    error
	}
	done := make(chan execution, 1)
	go func() {
		report, err := Execute(ctx, workers)
		done <- execution{report: report, err: err}
	}()
	await(t, ctx.entered)
	cancel()
	close(ctx.release)
	result := await(t, done)
	if result.err != context.Canceled || !reflect.DeepEqual(result.report, Report{}) || calls.Load() != 0 {
		t.Fatalf("gate cancellation=(%+v,%v) callback calls=%d", result.report, result.err, calls.Load())
	}
}

func TestExecuteRunsAllWorkersAfterPeerFailureAndSelectsFirstInputError(t *testing.T) {
	const count = 3
	started := make(chan int, count)
	finished := make(chan int, count)
	release := []chan struct{}{make(chan struct{}), make(chan struct{}), make(chan struct{})}
	firstFailure := errors.New("input worker one failed")
	laterFailure := errors.New("input worker two failed first")
	workers := make([]Worker, count)
	for i := range workers {
		id := i
		workers[i] = func(context.Context) error {
			started <- id
			<-release[id]
			finished <- id
			switch id {
			case 1:
				return firstFailure
			case 2:
				return laterFailure
			default:
				return nil
			}
		}
	}
	type execution struct {
		report Report
		err    error
	}
	done := make(chan execution, 1)
	go func() {
		report, err := Execute(context.Background(), workers)
		done <- execution{report: report, err: err}
	}()
	for range count {
		await(t, started)
	}
	close(release[2])
	if got := await(t, finished); got != 2 {
		t.Fatalf("first finished worker=%d", got)
	}
	select {
	case result := <-done:
		t.Fatalf("peer failure canceled blocked workers: %+v %v", result.report, result.err)
	default:
	}
	close(release[1])
	if got := await(t, finished); got != 1 {
		t.Fatalf("second finished worker=%d", got)
	}
	close(release[0])
	if got := await(t, finished); got != 0 {
		t.Fatalf("last finished worker=%d", got)
	}
	result := await(t, done)
	var workerErr *WorkerError
	if !errors.As(result.err, &workerErr) || workerErr.Index != 1 || workerErr.Cause != firstFailure || !errors.Is(result.err, firstFailure) {
		t.Fatalf("selected error=%v, want lowest-index cause", result.err)
	}
	if !reflect.DeepEqual(result.report.Outcomes, []error{nil, firstFailure, laterFailure}) {
		t.Fatalf("outcomes=%v", result.report.Outcomes)
	}
}

func TestExecuteCancellationAfterGatePreservesAllOutcomes(t *testing.T) {
	const count = 6
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	started := make(chan struct{}, count)
	workers := make([]Worker, count)
	for i := range workers {
		workers[i] = func(ctx context.Context) error {
			started <- struct{}{}
			<-ctx.Done()
			return nil
		}
	}
	type execution struct {
		report Report
		err    error
	}
	done := make(chan execution, 1)
	go func() {
		report, err := Execute(ctx, workers)
		done <- execution{report: report, err: err}
	}()
	for range count {
		await(t, started)
	}
	cancel()
	result := await(t, done)
	if result.err != nil || len(result.report.Outcomes) != count {
		t.Fatalf("post-gate cancellation=(%+v,%v)", result.report, result.err)
	}
	for i, outcome := range result.report.Outcomes {
		if outcome != nil {
			t.Fatalf("outcome %d=%v", i, outcome)
		}
	}
}

func TestExecuteConcurrentCallsShareOnlyCallerSynchronizedState(t *testing.T) {
	const calls = 2
	const each = 2
	started := make(chan struct{}, calls*each)
	release := make(chan struct{})
	var mu sync.Mutex
	active, maximum, shared := 0, 0, 0
	type execution struct {
		report Report
		err    error
	}
	dones := make([]chan execution, calls)
	for call := 0; call < calls; call++ {
		workers := make([]Worker, each)
		for i := range workers {
			workers[i] = func(context.Context) error {
				mu.Lock()
				active++
				shared++
				if active > maximum {
					maximum = active
				}
				mu.Unlock()
				started <- struct{}{}
				<-release
				mu.Lock()
				active--
				mu.Unlock()
				return nil
			}
		}
		dones[call] = make(chan execution, 1)
		go func(done chan<- execution, batch []Worker) {
			report, err := Execute(context.Background(), batch)
			done <- execution{report: report, err: err}
		}(dones[call], workers)
	}
	for range calls * each {
		await(t, started)
	}
	close(release)
	for _, done := range dones {
		result := await(t, done)
		if result.err != nil || len(result.report.Outcomes) != each {
			t.Fatalf("concurrent call result/error=(%+v,%v)", result.report, result.err)
		}
	}
	mu.Lock()
	defer mu.Unlock()
	if shared != calls*each || active != 0 || maximum != calls*each {
		t.Fatalf("shared counters=%d active=%d maximum=%d", shared, active, maximum)
	}
}

func TestWorkerErrorFormatsAndUnwraps(t *testing.T) {
	workerErr := &WorkerError{Index: 4, Cause: storageschedulestate.ErrActor}
	if workerErr.Error() != "worker 4: actor ID is outside the schedule" || workerErr.Unwrap() != storageschedulestate.ErrActor {
		t.Fatalf("WorkerError=(%q,%v)", workerErr.Error(), workerErr.Unwrap())
	}
}

func FuzzExecuteWorkerAdmission(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte{1, 0, 1, 1, 0, 1, 2})
	f.Add([]byte{63, 1, 1, 0, 0, 1})
	f.Fuzz(func(t *testing.T, input []byte) {
		count := 1
		if len(input) != 0 {
			count += int(input[0] % byte(storageschedulestate.MaxTasks))
		}
		workers := make([]Worker, count)
		for i := range workers {
			index := i
			workers[i] = func(context.Context) error {
				if len(input) > 1 && input[1]%3 == byte(index%3) {
					return errors.New("fuzz outcome")
				}
				return nil
			}
		}
		report, err := Execute(context.Background(), workers)
		if len(report.Outcomes) != count {
			t.Fatalf("outcomes=%d, want %d", len(report.Outcomes), count)
		}
		first := -1
		for i, outcome := range report.Outcomes {
			if outcome != nil && first < 0 {
				first = i
			}
		}
		if first < 0 && err != nil {
			t.Fatalf("all nil outcomes returned error: %v", err)
		}
		if first >= 0 {
			var workerErr *WorkerError
			if !errors.As(err, &workerErr) || workerErr.Index != first || workerErr.Cause != report.Outcomes[first] {
				t.Fatalf("first error=%d outcomes=%v error=%v", first, report.Outcomes, err)
			}
		}
	})
}
