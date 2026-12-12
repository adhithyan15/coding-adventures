package storagescheduledworkers

import (
	"context"
	"errors"
	"math/rand"
	"reflect"
	"sync/atomic"
	"testing"
	"time"

	storageschedulereplay "github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-replay"
	storageschedulestate "github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state"
)

type callbackEvent struct {
	worker uint8
	value  storageschedulereplay.Observation
}

type typedNilContext struct{}

func (*typedNilContext) Deadline() (deadline time.Time, ok bool) { return time.Time{}, false }
func (*typedNilContext) Done() <-chan struct{}                   { return nil }
func (*typedNilContext) Err() error                              { return nil }
func (*typedNilContext) Value(any) any                           { return nil }

func observeModel(t testing.TB, got, want storageschedulereplay.Result) {
	t.Helper()
	if got.Applied != want.Applied || got.Outcome != want.Outcome || !reflect.DeepEqual(got.Trace, want.Trace) || !reflect.DeepEqual(storageschedulestate.Snapshot(got.State), storageschedulestate.Snapshot(want.State)) {
		t.Fatalf("model=%+v tasks=%v, want %+v tasks=%v", got, storageschedulestate.Snapshot(got.State), want, storageschedulestate.Snapshot(want.State))
	}
}

func testWorkers(count int, events chan<- callbackEvent) []Worker {
	workers := make([]Worker, count)
	for i := range workers {
		id := uint8(i + 1)
		workers[i] = func(_ context.Context, observation storageschedulereplay.Observation) error {
			events <- callbackEvent{worker: id, value: observation}
			return nil
		}
	}
	return workers
}

func TestExecuteDispatchesOrderedObservationsToActorWorkers(t *testing.T) {
	start, _ := storageschedulestate.New(2)
	commands := []storageschedulestate.Command{
		{Actor: 1, Action: storageschedulestate.Park},
		{Actor: 2, Action: storageschedulestate.Wake, Target: 1},
		{Actor: 1, Action: storageschedulestate.Finish},
		{Actor: 2, Action: storageschedulestate.Finish},
	}
	events := make(chan callbackEvent, len(commands))
	report, err := Execute(context.Background(), start, commands, testWorkers(2, events))
	if err != nil || report.Acknowledged != len(commands) || report.Model.Outcome != storageschedulereplay.Completed {
		t.Fatalf("report/error=(%+v,%v)", report, err)
	}
	if len(report.Model.Trace) != len(commands) {
		t.Fatalf("admitted trace length=%d", len(report.Model.Trace))
	}
	for i, want := range report.Model.Trace {
		got := <-events
		if got.worker != want.Command.Actor || got.value != want {
			t.Fatalf("event %d=%+v, want worker %d observation %+v", i, got, want.Command.Actor, want)
		}
	}
}

func TestExecuteCompletesModelBeforeAnyCallback(t *testing.T) {
	start, _ := storageschedulestate.New(2)
	commands := []storageschedulestate.Command{
		{Actor: 1, Action: storageschedulestate.Yield},
		{Actor: 2, Action: storageschedulestate.Wake, Target: 0},
		{Actor: 1, Action: storageschedulestate.Finish},
	}
	var calls atomic.Int32
	workers := []Worker{
		func(context.Context, storageschedulereplay.Observation) error { calls.Add(1); return nil },
		func(context.Context, storageschedulereplay.Observation) error { calls.Add(1); return nil },
	}
	report, err := Execute(context.Background(), start, commands, workers)
	var turnErr *storageschedulereplay.TurnError
	if !errors.As(err, &turnErr) || turnErr.Index != 1 || turnErr.Cause != storageschedulestate.ErrTarget || !errors.Is(err, storageschedulestate.ErrTarget) {
		t.Fatalf("preflight error=%v", err)
	}
	if calls.Load() != 0 || report.Acknowledged != 0 || report.Model.Outcome != storageschedulereplay.Refused || report.Model.Applied != 1 || len(report.Model.Trace) != 1 {
		t.Fatalf("callbacks ran or model prefix lost: calls=%d report=%+v", calls.Load(), report)
	}
}

func TestExecuteValidatesWorkersBeforeDispatch(t *testing.T) {
	start, _ := storageschedulestate.New(2)
	commands := []storageschedulestate.Command{{Actor: 1, Action: storageschedulestate.Yield}}
	var calls atomic.Int32
	valid := Worker(func(context.Context, storageschedulereplay.Observation) error { calls.Add(1); return nil })
	for _, workers := range [][]Worker{{valid}, {valid, nil}} {
		report, err := Execute(context.Background(), start, commands, workers)
		if err != ErrWorkers || report.Acknowledged != 0 || report.Model.Applied != 1 || calls.Load() != 0 {
			t.Fatalf("workers=%v result/error=(%+v,%v), callbacks=%d", workers, report, err, calls.Load())
		}
	}
}

func TestExecuteReturnsFirstCallbackFailureAndJoinsWorkers(t *testing.T) {
	start, _ := storageschedulestate.New(2)
	commands := []storageschedulestate.Command{
		{Actor: 1, Action: storageschedulestate.Yield},
		{Actor: 2, Action: storageschedulestate.Yield},
		{Actor: 1, Action: storageschedulestate.Finish},
	}
	callbackFailure := errors.New("worker refused turn")
	events := make(chan callbackEvent, 3)
	workers := testWorkers(2, events)
	workers[1] = func(_ context.Context, observation storageschedulereplay.Observation) error {
		events <- callbackEvent{worker: 2, value: observation}
		return callbackFailure
	}
	report, err := Execute(context.Background(), start, commands, workers)
	var workerErr *WorkerError
	if !errors.As(err, &workerErr) || workerErr.Index != 1 || workerErr.Cause != callbackFailure || !errors.Is(err, callbackFailure) {
		t.Fatalf("worker error=%v", err)
	}
	if report.Acknowledged != 1 || report.Model.Applied != 3 || len(report.Model.Trace) != 3 || len(events) != 2 {
		t.Fatalf("failure prefix/report=%+v callback events=%d", report, len(events))
	}
	if first, second := <-events, <-events; first.worker != 1 || second.worker != 2 || first.value != report.Model.Trace[0] || second.value != report.Model.Trace[1] {
		t.Fatalf("callbacks after/failure order: first=%+v second=%+v", first, second)
	}
}

func TestExecuteChecksCancellationBeforeFirstDispatch(t *testing.T) {
	start, _ := storageschedulestate.New(1)
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	var calls atomic.Int32
	report, err := Execute(ctx, start, []storageschedulestate.Command{{Actor: 1, Action: storageschedulestate.Yield}}, []Worker{
		func(context.Context, storageschedulereplay.Observation) error { calls.Add(1); return nil },
	})
	if err != context.Canceled || calls.Load() != 0 || report.Acknowledged != 0 || report.Model.Applied != 1 {
		t.Fatalf("pre-dispatch cancellation result/error=(%+v,%v) calls=%d", report, err, calls.Load())
	}
}

func TestExecuteCancellationDuringCallbackPreservesAcknowledgement(t *testing.T) {
	start, _ := storageschedulestate.New(2)
	commands := []storageschedulestate.Command{
		{Actor: 1, Action: storageschedulestate.Yield},
		{Actor: 2, Action: storageschedulestate.Yield},
	}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	started := make(chan struct{}, 1)
	var secondCalls atomic.Int32
	workers := []Worker{
		func(ctx context.Context, _ storageschedulereplay.Observation) error {
			started <- struct{}{}
			<-ctx.Done()
			return nil
		},
		func(context.Context, storageschedulereplay.Observation) error { secondCalls.Add(1); return nil },
	}
	type result struct {
		report Report
		err    error
	}
	done := make(chan result, 1)
	go func() {
		report, err := Execute(ctx, start, commands, workers)
		done <- result{report: report, err: err}
	}()
	<-started
	cancel()
	got := <-done
	if got.err != context.Canceled || got.report.Acknowledged != 1 || got.report.Model.Applied != 2 || secondCalls.Load() != 0 {
		t.Fatalf("during-callback cancellation=(%+v,%v), second calls=%d", got.report, got.err, secondCalls.Load())
	}
}

func TestExecutePreservesCallbackErrorWhenCancellationArrives(t *testing.T) {
	start, _ := storageschedulestate.New(1)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	callbackFailure := errors.New("callback result after cancellation")
	started := make(chan struct{}, 1)
	done := make(chan error, 1)
	go func() {
		_, err := Execute(ctx, start, []storageschedulestate.Command{{Actor: 1, Action: storageschedulestate.Yield}}, []Worker{
			func(ctx context.Context, _ storageschedulereplay.Observation) error {
				started <- struct{}{}
				<-ctx.Done()
				return callbackFailure
			},
		})
		done <- err
	}()
	<-started
	cancel()
	err := <-done
	var workerErr *WorkerError
	if !errors.As(err, &workerErr) || workerErr.Index != 0 || workerErr.Cause != callbackFailure {
		t.Fatalf("cancelled callback result=%v", err)
	}
}

func TestExecuteZeroObservationDoesNotStartWorkers(t *testing.T) {
	start, _ := storageschedulestate.New(1)
	start, _ = storageschedulestate.Apply(start, storageschedulestate.Command{Actor: 1, Action: storageschedulestate.Finish})
	var calls atomic.Int32
	report, err := Execute(context.Background(), start, []storageschedulestate.Command{{Actor: 0}}, []Worker{
		func(context.Context, storageschedulereplay.Observation) error { calls.Add(1); return nil },
	})
	if err != nil || report.Model.Outcome != storageschedulereplay.Completed || report.Acknowledged != 0 || len(report.Model.Trace) != 0 || calls.Load() != 0 {
		t.Fatalf("zero observation result/error=(%+v,%v) calls=%d", report, err, calls.Load())
	}
}

func TestExecuteNilContextAndWorkerErrorFormatting(t *testing.T) {
	start, _ := storageschedulestate.New(1)
	for _, ctx := range []context.Context{nil, (*typedNilContext)(nil)} {
		if report, err := Execute(ctx, start, nil, nil); err != ErrContext || !reflect.DeepEqual(report, Report{}) {
			t.Fatalf("nil context result/error=(%+v,%v)", report, err)
		}
	}
	workerErr := &WorkerError{Index: 4, Cause: storageschedulestate.ErrActor}
	if workerErr.Error() != "worker turn 4: actor ID is outside the schedule" || workerErr.Unwrap() != storageschedulestate.ErrActor {
		t.Fatalf("worker error formatting/unwrap=(%q,%v)", workerErr.Error(), workerErr.Unwrap())
	}
}

func TestSeededReplayHistoriesUseMatchingWorkerLanes(t *testing.T) {
	for seed := int64(43101); seed < 43133; seed++ {
		rng := rand.New(rand.NewSource(seed))
		count := uint8(1 + rng.Intn(8))
		start, _ := storageschedulestate.New(count)
		commands := make([]storageschedulestate.Command, 256)
		for i := range commands {
			commands[i] = storageschedulestate.Command{
				Actor:  uint8(rng.Intn(int(count) + 2)),
				Action: storageschedulestate.Action(rng.Intn(int(storageschedulestate.Finish) + 2)),
				Target: uint8(rng.Intn(int(count) + 2)),
			}
		}
		model, modelErr := storageschedulereplay.Replay(start, commands)
		events := make(chan callbackEvent, len(commands))
		report, err := Execute(context.Background(), start, commands, testWorkers(int(count), events))
		observeModel(t, report.Model, model)
		if modelErr != nil {
			if err == nil || report.Acknowledged != 0 || len(events) != 0 {
				t.Fatalf("seed %d admitted refused model: report=%+v err=%v events=%d", seed, report, err, len(events))
			}
			continue
		}
		if err != nil || report.Acknowledged != len(model.Trace) || len(events) != len(model.Trace) {
			t.Fatalf("seed %d report/error=(%+v,%v) events=%d", seed, report, err, len(events))
		}
		for index, expected := range model.Trace {
			got := <-events
			if got.worker != expected.Command.Actor || got.value != expected {
				t.Fatalf("seed %d event %d=%+v want actor %d/%+v", seed, index, got, expected.Command.Actor, expected)
			}
		}
	}
}

func FuzzExecuteAdmission(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte{2, 1, 2, 0, 2, 3, 1, 3, 4, 0})
	f.Add([]byte{4, 255, 0, 3, 1, 5, 2, 2, 0, 3})
	f.Fuzz(func(t *testing.T, input []byte) {
		count := uint8(1)
		if len(input) != 0 {
			count = input[0]%4 + 1
		}
		start, err := storageschedulestate.New(count)
		if err != nil {
			t.Fatal(err)
		}
		limit := len(input)
		if limit > 1+64*3 {
			limit = 1 + 64*3
		}
		commands := make([]storageschedulestate.Command, 0, (limit-1)/3)
		for offset := 1; offset+2 < limit; offset += 3 {
			commands = append(commands, storageschedulestate.Command{
				Actor:  uint8(input[offset] % (count + 2)),
				Action: storageschedulestate.Action(input[offset+1] % (uint8(storageschedulestate.Finish) + 2)),
				Target: uint8(input[offset+2] % (count + 2)),
			})
		}
		model, modelErr := storageschedulereplay.Replay(start, commands)
		events := make(chan callbackEvent, len(commands))
		report, gotErr := Execute(context.Background(), start, commands, testWorkers(int(count), events))
		observeModel(t, report.Model, model)
		if modelErr != nil {
			if gotErr == nil || report.Acknowledged != 0 || len(events) != 0 {
				t.Fatalf("refused model ran callbacks: error=%v ack=%d events=%d", gotErr, report.Acknowledged, len(events))
			}
			return
		}
		if gotErr != nil || report.Acknowledged != len(model.Trace) || len(events) != len(model.Trace) {
			t.Fatalf("admitted model result/error=(%+v,%v), events=%d", report, gotErr, len(events))
		}
		for _, expected := range model.Trace {
			got := <-events
			if got.worker != expected.Command.Actor || got.value != expected {
				t.Fatalf("dispatched wrong worker observation: got=%+v want=%+v", got, expected)
			}
		}
	})
}
