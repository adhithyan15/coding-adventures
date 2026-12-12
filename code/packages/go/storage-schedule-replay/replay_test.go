package storageschedulereplay

import (
	"errors"
	"math/rand"
	"reflect"
	"testing"

	storageschedulestate "github.com/adhithyan15/coding-adventures/code/packages/go/storage-schedule-state"
)

type modelState struct {
	count  uint8
	phases [storageschedulestate.MaxTasks]storageschedulestate.Phase
}

type modelResult struct {
	state   modelState
	applied int
	outcome Outcome
	trace   []Observation
}

func newModel(count uint8) modelState {
	state := modelState{count: count}
	for i := 0; i < int(count); i++ {
		state.phases[i] = storageschedulestate.Runnable
	}
	return state
}

func modelSnapshot(state modelState) []storageschedulestate.Task {
	if state.count == 0 || state.count > storageschedulestate.MaxTasks {
		return []storageschedulestate.Task{}
	}
	result := make([]storageschedulestate.Task, int(state.count))
	for i := 0; i < int(state.count); i++ {
		result[i] = storageschedulestate.Task{ID: uint8(i + 1), Phase: state.phases[i]}
	}
	return result
}

func modelTerminal(state modelState) (Outcome, bool) {
	runnable, parked, finished := 0, 0, 0
	for i := 0; i < int(state.count); i++ {
		switch state.phases[i] {
		case storageschedulestate.Runnable:
			runnable++
		case storageschedulestate.Parked:
			parked++
		case storageschedulestate.Finished:
			finished++
		}
	}
	if finished == int(state.count) {
		return Completed, true
	}
	if runnable == 0 && parked != 0 {
		return Blocked, true
	}
	return 0, false
}

func modelStep(state modelState, command storageschedulestate.Command) (modelState, error) {
	if state.count == 0 || state.count > storageschedulestate.MaxTasks {
		return state, storageschedulestate.ErrState
	}
	if command.Action < storageschedulestate.Yield || command.Action > storageschedulestate.Finish {
		return state, storageschedulestate.ErrAction
	}
	if command.Actor == 0 || command.Actor > state.count {
		return state, storageschedulestate.ErrActor
	}
	actor := int(command.Actor - 1)
	if state.phases[actor] != storageschedulestate.Runnable {
		return state, storageschedulestate.ErrActorPhase
	}
	next := state
	switch command.Action {
	case storageschedulestate.Yield:
		if command.Target != 0 {
			return state, storageschedulestate.ErrTarget
		}
	case storageschedulestate.Park:
		if command.Target != 0 {
			return state, storageschedulestate.ErrTarget
		}
		next.phases[actor] = storageschedulestate.Parked
	case storageschedulestate.Wake:
		if command.Target == 0 || command.Target > state.count || command.Target == command.Actor {
			return state, storageschedulestate.ErrTarget
		}
		target := int(command.Target - 1)
		if state.phases[target] != storageschedulestate.Parked {
			return state, storageschedulestate.ErrTargetPhase
		}
		next.phases[target] = storageschedulestate.Runnable
	case storageschedulestate.Finish:
		if command.Target != 0 {
			return state, storageschedulestate.ErrTarget
		}
		next.phases[actor] = storageschedulestate.Finished
	}
	return next, nil
}

func modelReplay(state modelState, commands []storageschedulestate.Command) (modelResult, error) {
	result := modelResult{state: state, trace: []Observation{}}
	if outcome, terminal := modelTerminal(state); terminal {
		result.outcome = outcome
		return result, nil
	}
	for index, command := range commands {
		next, err := modelStep(result.state, command)
		if err != nil {
			result.outcome = Refused
			return result, &TurnError{Index: index, Cause: err}
		}
		phases := modelSnapshot(next)
		observation := Observation{Command: command, ActorPhase: phases[int(command.Actor-1)].Phase}
		if command.Action == storageschedulestate.Wake {
			observation.TargetPhase = phases[int(command.Target-1)].Phase
		}
		result.state = next
		result.applied++
		result.trace = append(result.trace, observation)
		if outcome, terminal := modelTerminal(next); terminal {
			result.outcome = outcome
			return result, nil
		}
	}
	result.outcome = Exhausted
	return result, nil
}

func compare(t testing.TB, start storageschedulestate.State, model modelState, commands []storageschedulestate.Command) (Result, error) {
	t.Helper()
	before := append([]storageschedulestate.Command(nil), commands...)
	want, wantErr := modelReplay(model, commands)
	got, gotErr := Replay(start, commands)
	if len(commands) != len(before) {
		t.Fatal("Replay changed the caller's command slice length")
	}
	for i := range commands {
		if commands[i] != before[i] {
			t.Fatalf("Replay changed caller command %d", i)
		}
	}
	if got.Applied != want.applied || got.Outcome != want.outcome || !reflect.DeepEqual(got.Trace, want.trace) || !reflect.DeepEqual(storageschedulestate.Snapshot(got.State), modelSnapshot(want.state)) {
		t.Fatalf("Replay result=%+v tasks=%v, want applied=%d outcome=%d trace=%v tasks=%v", got, storageschedulestate.Snapshot(got.State), want.applied, want.outcome, want.trace, modelSnapshot(want.state))
	}
	if wantErr == nil {
		if gotErr != nil {
			t.Fatalf("unexpected error: %v", gotErr)
		}
	} else if wantErr == storageschedulestate.ErrState {
		if gotErr != storageschedulestate.ErrState {
			t.Fatalf("error=%v, want ErrState", gotErr)
		}
	} else {
		var wantTurn, gotTurn *TurnError
		if !errors.As(wantErr, &wantTurn) || !errors.As(gotErr, &gotTurn) || gotTurn.Index != wantTurn.Index || gotTurn.Cause != wantTurn.Cause || !errors.Is(gotErr, wantTurn.Cause) {
			t.Fatalf("error=%v, want TurnError(index=%d,cause=%v)", gotErr, wantTurn.Index, wantTurn.Cause)
		}
	}
	return got, gotErr
}

func TestTerminalEntryAndMidInputOutcomes(t *testing.T) {
	finished, _ := storageschedulestate.New(2)
	finished, _ = storageschedulestate.Apply(finished, storageschedulestate.Command{Actor: 1, Action: storageschedulestate.Finish})
	finished, _ = storageschedulestate.Apply(finished, storageschedulestate.Command{Actor: 2, Action: storageschedulestate.Finish})
	got, err := Replay(finished, []storageschedulestate.Command{{Actor: 0, Action: 0}})
	if err != nil || got.Outcome != Completed || got.Applied != 0 || len(got.Trace) != 0 {
		t.Fatalf("completed entry result/error=(%+v,%v)", got, err)
	}

	one, _ := storageschedulestate.New(1)
	commands := []storageschedulestate.Command{
		{Actor: 1, Action: storageschedulestate.Finish},
		{Actor: 0, Action: 0},
	}
	got, err = Replay(one, commands)
	if err != nil || got.Outcome != Completed || got.Applied != 1 || len(got.Trace) != 1 {
		t.Fatalf("completed mid-input result/error=(%+v,%v)", got, err)
	}

	live, _ := storageschedulestate.New(2)
	got, err = Replay(live, []storageschedulestate.Command{{Actor: 1, Action: storageschedulestate.Yield}})
	if err != nil || got.Outcome != Exhausted || got.Applied != 1 || len(got.Trace) != 1 {
		t.Fatalf("live exhaustion result/error=(%+v,%v)", got, err)
	}
}

func TestReplayStopsAtBlockedStateAndPreservesSuffix(t *testing.T) {
	state, _ := storageschedulestate.New(2)
	commands := []storageschedulestate.Command{
		{Actor: 1, Action: storageschedulestate.Park},
		{Actor: 2, Action: storageschedulestate.Park},
		{Actor: 1, Action: storageschedulestate.Yield},
	}
	got, err := Replay(state, commands)
	wantState, _ := storageschedulestate.Apply(state, commands[0])
	wantState, _ = storageschedulestate.Apply(wantState, commands[1])
	if err != nil || got.Outcome != Blocked || got.Applied != 2 || len(got.Trace) != 2 || !reflect.DeepEqual(storageschedulestate.Snapshot(got.State), storageschedulestate.Snapshot(wantState)) {
		t.Fatalf("blocked result/error=(%+v,%v)", got, err)
	}
	blocked, _ := storageschedulestate.New(1)
	blocked, _ = storageschedulestate.Apply(blocked, storageschedulestate.Command{Actor: 1, Action: storageschedulestate.Park})
	got, err = Replay(blocked, commands)
	if err != nil || got.Outcome != Blocked || got.Applied != 0 || len(got.Trace) != 0 {
		t.Fatalf("blocked entry result/error=(%+v,%v)", got, err)
	}
}

func TestReplayRejectsParkedOrFinishedActor(t *testing.T) {
	parked, _ := storageschedulestate.New(2)
	parked, _ = storageschedulestate.Apply(parked, storageschedulestate.Command{Actor: 1, Action: storageschedulestate.Park})
	finished, _ := storageschedulestate.New(2)
	finished, _ = storageschedulestate.Apply(finished, storageschedulestate.Command{Actor: 1, Action: storageschedulestate.Finish})
	for _, item := range []struct {
		name  string
		state storageschedulestate.State
	}{
		{"parked", parked},
		{"finished", finished},
	} {
		t.Run(item.name, func(t *testing.T) {
			commands := []storageschedulestate.Command{
				{Actor: 1, Action: storageschedulestate.Yield},
				{Actor: 2, Action: storageschedulestate.Yield},
			}
			got, err := Replay(item.state, commands)
			var turnErr *TurnError
			if !errors.As(err, &turnErr) || turnErr.Index != 0 || turnErr.Cause != storageschedulestate.ErrActorPhase || got.Outcome != Refused || got.Applied != 0 || len(got.Trace) != 0 {
				t.Fatalf("result/error=(%+v,%v)", got, err)
			}
		})
	}
}

func TestReplayReturnsFirstRefusalWithExactIndexAndCause(t *testing.T) {
	start, _ := storageschedulestate.New(2)
	commands := []storageschedulestate.Command{
		{Actor: 1, Action: storageschedulestate.Yield},
		{Actor: 2, Action: storageschedulestate.Wake, Target: 0},
		{Actor: 1, Action: storageschedulestate.Finish},
	}
	got, err := Replay(start, commands)
	var turnErr *TurnError
	if !errors.As(err, &turnErr) || turnErr.Index != 1 || turnErr.Cause != storageschedulestate.ErrTarget || !errors.Is(err, storageschedulestate.ErrTarget) {
		t.Fatalf("error=%v, want TurnError at 1 wrapping ErrTarget", err)
	}
	if got.Outcome != Refused || got.Applied != 1 || len(got.Trace) != 1 || got.Trace[0].Command != commands[0] || storageschedulestate.Snapshot(got.State)[0].Phase != storageschedulestate.Runnable {
		t.Fatalf("refused result=%+v", got)
	}
	_, err = Replay(start, []storageschedulestate.Command{{Actor: 0, Action: storageschedulestate.Yield}})
	if !errors.As(err, &turnErr) || turnErr.Index != 0 || turnErr.Cause != storageschedulestate.ErrActor {
		t.Fatalf("actor refusal=%v", err)
	}
}

func TestTurnErrorFormatsAndUnwrapsCause(t *testing.T) {
	turn := &TurnError{Index: 2, Cause: storageschedulestate.ErrActor}
	if turn.Error() != "turn 2: actor ID is outside the schedule" || turn.Unwrap() != storageschedulestate.ErrActor {
		t.Fatalf("TurnError formatting/unwrap=(%q,%v)", turn.Error(), turn.Unwrap())
	}
}

func TestTraceCapturesPostTurnPhasesAndIsDetached(t *testing.T) {
	start, _ := storageschedulestate.New(2)
	commands := []storageschedulestate.Command{
		{Actor: 1, Action: storageschedulestate.Park},
		{Actor: 2, Action: storageschedulestate.Wake, Target: 1},
	}
	before := append([]storageschedulestate.Command(nil), commands...)
	got, err := Replay(start, commands)
	if err != nil || !reflect.DeepEqual(commands, before) || len(got.Trace) != 2 {
		t.Fatalf("result/error=(%+v,%v)", got, err)
	}
	if got.Trace[0].ActorPhase != storageschedulestate.Parked || got.Trace[0].TargetPhase != 0 || got.Trace[1].ActorPhase != storageschedulestate.Runnable || got.Trace[1].TargetPhase != storageschedulestate.Runnable {
		t.Fatalf("trace=%+v", got.Trace)
	}
	got.Trace[0] = Observation{Command: storageschedulestate.Command{Actor: 99}}
	again, err := Replay(start, commands)
	if err != nil || again.Trace[0].Command != commands[0] || again.Trace[0].ActorPhase != storageschedulestate.Parked {
		t.Fatalf("mutated returned trace affected replay: %+v, %v", again, err)
	}
	if !reflect.DeepEqual(storageschedulestate.Snapshot(start), []storageschedulestate.Task{{ID: 1, Phase: storageschedulestate.Runnable}, {ID: 2, Phase: storageschedulestate.Runnable}}) {
		t.Fatal("replay changed starting state")
	}
}

func TestReplayRejectsInvalidInputsBeforeTraceAllocation(t *testing.T) {
	invalid := storageschedulestate.State{}
	if got, err := Replay(invalid, nil); err != storageschedulestate.ErrState || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("invalid state result/error=(%+v,%v)", got, err)
	}
	tooLong := make([]storageschedulestate.Command, MaxTurns+1)
	if got, err := Replay(invalid, tooLong); err != ErrTurnLimit || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("length precedence result/error=(%+v,%v)", got, err)
	}
	start, _ := storageschedulestate.New(1)
	commands := make([]storageschedulestate.Command, MaxTurns)
	for i := range commands {
		commands[i] = storageschedulestate.Command{Actor: 1, Action: storageschedulestate.Yield}
	}
	got, err := Replay(start, commands)
	if err != nil || got.Outcome != Exhausted || got.Applied != MaxTurns || len(got.Trace) != MaxTurns {
		t.Fatalf("maximum replay result/error=(applied=%d outcome=%d trace=%d, %v)", got.Applied, got.Outcome, len(got.Trace), err)
	}
}

func TestEveryShortHistoryAgainstIndependentModel(t *testing.T) {
	start, _ := storageschedulestate.New(3)
	model := newModel(3)
	commands := make([]storageschedulestate.Command, 0, 150)
	for action := uint8(0); action <= uint8(storageschedulestate.Finish)+1; action++ {
		for actor := uint8(0); actor <= 4; actor++ {
			for target := uint8(0); target <= 4; target++ {
				commands = append(commands, storageschedulestate.Command{Actor: actor, Action: storageschedulestate.Action(action), Target: target})
			}
		}
	}
	compare(t, start, model, nil)
	for _, first := range commands {
		compare(t, start, model, []storageschedulestate.Command{first})
	}
	for _, first := range commands {
		for _, second := range commands {
			compare(t, start, model, []storageschedulestate.Command{first, second})
		}
	}
}

func TestSeededLongHistoriesAgainstIndependentModel(t *testing.T) {
	for seed := int64(42052); seed < 42084; seed++ {
		rng := rand.New(rand.NewSource(seed))
		count := uint8(1 + rng.Intn(8))
		start, _ := storageschedulestate.New(count)
		commands := make([]storageschedulestate.Command, 512)
		for i := range commands {
			commands[i] = storageschedulestate.Command{
				Actor:  uint8(rng.Intn(int(count) + 2)),
				Action: storageschedulestate.Action(rng.Intn(int(storageschedulestate.Finish) + 2)),
				Target: uint8(rng.Intn(int(count) + 2)),
			}
		}
		compare(t, start, newModel(count), commands)

		valid := make([]storageschedulestate.Command, 512)
		for i := range valid {
			valid[i] = storageschedulestate.Command{
				Actor: uint8(rng.Intn(int(count)) + 1), Action: storageschedulestate.Yield,
			}
		}
		result, err := compare(t, start, newModel(count), valid)
		if err != nil || result.Outcome != Exhausted || result.Applied != len(valid) {
			t.Fatalf("seed %d valid yield history applied=%d outcome=%d err=%v", seed, result.Applied, result.Outcome, err)
		}
	}
}

func FuzzReplayCommandSequence(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte{3, 1, 2, 0, 2, 3, 1, 3, 4, 0})
	f.Add([]byte{1, 1, 4, 0, 0, 1, 0, 0})
	f.Fuzz(func(t *testing.T, input []byte) {
		count := uint8(1)
		if len(input) != 0 {
			count = input[0]%8 + 1
		}
		start, err := storageschedulestate.New(count)
		if err != nil {
			t.Fatal(err)
		}
		limit := len(input)
		if limit > 1+MaxTurns*3 {
			limit = 1 + MaxTurns*3
		}
		commands := make([]storageschedulestate.Command, 0, (limit-1)/3)
		for offset := 1; offset+2 < limit; offset += 3 {
			commands = append(commands, storageschedulestate.Command{
				Actor:  uint8(input[offset] % (count + 2)),
				Action: storageschedulestate.Action(input[offset+1] % (uint8(storageschedulestate.Finish) + 2)),
				Target: uint8(input[offset+2] % (count + 2)),
			})
		}
		compare(t, start, newModel(count), commands)
	})
}
