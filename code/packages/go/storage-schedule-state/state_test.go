package storageschedulestate

import (
	"bytes"
	"reflect"
	"testing"
)

type modelState struct {
	count  uint8
	phases [MaxTasks]Phase
}

func modelNew(count uint8) (modelState, error) {
	if count == 0 || count > MaxTasks {
		return modelState{}, ErrTaskCount
	}
	state := modelState{count: count}
	for i := 0; i < int(count); i++ {
		state.phases[i] = Runnable
	}
	return state, nil
}

func modelApply(state modelState, command Command) (modelState, error) {
	if !modelValid(state) {
		return state, ErrState
	}
	if command.Action < Yield || command.Action > Finish {
		return state, ErrAction
	}
	if command.Actor == 0 || command.Actor > state.count {
		return state, ErrActor
	}
	actor := int(command.Actor - 1)
	if state.phases[actor] != Runnable {
		return state, ErrActorPhase
	}
	next := state
	switch command.Action {
	case Yield:
		if command.Target != 0 {
			return state, ErrTarget
		}
	case Park:
		if command.Target != 0 {
			return state, ErrTarget
		}
		next.phases[actor] = Parked
	case Wake:
		if command.Target == 0 || command.Target > state.count || command.Target == command.Actor {
			return state, ErrTarget
		}
		target := int(command.Target - 1)
		if state.phases[target] != Parked {
			return state, ErrTargetPhase
		}
		next.phases[target] = Runnable
	case Finish:
		if command.Target != 0 {
			return state, ErrTarget
		}
		next.phases[actor] = Finished
	}
	return next, nil
}

func modelValid(state modelState) bool {
	if state.count == 0 || state.count > MaxTasks {
		return false
	}
	for i := 0; i < int(state.count); i++ {
		if state.phases[i] != Runnable && state.phases[i] != Parked && state.phases[i] != Finished {
			return false
		}
	}
	for i := int(state.count); i < MaxTasks; i++ {
		if state.phases[i] != 0 {
			return false
		}
	}
	return true
}

func modelTasks(state modelState) []Task {
	if !modelValid(state) {
		return []Task{}
	}
	result := make([]Task, int(state.count))
	for i := 0; i < int(state.count); i++ {
		result[i] = Task{ID: uint8(i + 1), Phase: state.phases[i]}
	}
	return result
}

func modelKey(state modelState) string {
	return string(append([]byte{state.count}, phaseBytes(state.phases)...))
}

func phaseBytes(phases [MaxTasks]Phase) []byte {
	result := make([]byte, len(phases))
	for i, phase := range phases {
		result[i] = byte(phase)
	}
	return result
}

func TestNewBoundsAndSnapshotsAreDetached(t *testing.T) {
	for _, count := range []uint8{0, 65} {
		got, err := New(count)
		if err != ErrTaskCount || got != (State{}) || len(Snapshot(got)) != 0 {
			t.Fatalf("New(%d)=(%+v,%v)", count, got, err)
		}
	}
	for _, count := range []uint8{1, 64} {
		got, err := New(count)
		if err != nil || len(Snapshot(got)) != int(count) {
			t.Fatalf("New(%d)=(%+v,%v)", count, got, err)
		}
		snapshot := Snapshot(got)
		for i, task := range snapshot {
			if task.ID != uint8(i+1) || task.Phase != Runnable {
				t.Fatalf("New(%d) snapshot[%d]=%+v", count, i, task)
			}
		}
		snapshot[0] = Task{ID: 64, Phase: Finished}
		if again := Snapshot(got); again[0] != (Task{ID: 1, Phase: Runnable}) {
			t.Fatalf("snapshot mutation reached state: %+v", again[0])
		}
	}
}

func TestApplyPreservesExactRefusalPrecedenceAndInput(t *testing.T) {
	parked, _ := New(2)
	parked, _ = Apply(parked, Command{Actor: 1, Action: Park})
	finishedTarget, _ := New(2)
	finishedTarget, _ = Apply(finishedTarget, Command{Actor: 2, Action: Finish})
	runnable, _ := New(2)
	for _, item := range []struct {
		name    string
		state   State
		command Command
		want    error
	}{
		{"uninitialized-first", State{}, Command{Action: 99, Actor: 99}, ErrState},
		{"action-before-actor", parked, Command{Action: 0, Actor: 0}, ErrAction},
		{"actor-range", parked, Command{Action: Yield, Actor: 3}, ErrActor},
		{"actor-phase-before-target", parked, Command{Action: Wake, Actor: 1, Target: 99}, ErrActorPhase},
		{"yield-target", parked, Command{Action: Yield, Actor: 2, Target: 1}, ErrTarget},
		{"park-target", parked, Command{Action: Park, Actor: 2, Target: 1}, ErrTarget},
		{"finish-target", parked, Command{Action: Finish, Actor: 2, Target: 1}, ErrTarget},
		{"wake-zero", parked, Command{Action: Wake, Actor: 2}, ErrTarget},
		{"wake-self", parked, Command{Action: Wake, Actor: 2, Target: 2}, ErrTarget},
		{"wake-range", parked, Command{Action: Wake, Actor: 2, Target: 3}, ErrTarget},
		{"wake-runnable", runnable, Command{Action: Wake, Actor: 1, Target: 2}, ErrTargetPhase},
		{"wake-finished", finishedTarget, Command{Action: Wake, Actor: 1, Target: 2}, ErrTargetPhase},
	} {
		t.Run(item.name, func(t *testing.T) {
			got, err := Apply(item.state, item.command)
			if err != item.want || got != item.state {
				t.Fatalf("Apply(%+v,%+v)=(%+v,%v), want original/%v", item.state, item.command, got, err, item.want)
			}
		})
	}
	for _, malformed := range []State{
		{count: 65},
		{count: 1, phases: [MaxTasks]Phase{99}},
		{count: 1, phases: [MaxTasks]Phase{Runnable, Parked}},
	} {
		got, err := Apply(malformed, Command{Action: Yield, Actor: 1})
		if err != ErrState || got != malformed {
			t.Fatalf("malformed state result=(%+v,%v)", got, err)
		}
		if len(Snapshot(malformed)) != 0 {
			t.Fatal("malformed state produced a snapshot")
		}
	}
}

func TestApplyRejectsNonRunnableActors(t *testing.T) {
	state, _ := New(2)
	state, _ = Apply(state, Command{Actor: 1, Action: Park})
	for _, phase := range []Phase{Parked, Finished} {
		bad := state
		bad.phases[0] = phase
		got, err := Apply(bad, Command{Actor: 1, Action: Yield})
		if err != ErrActorPhase || got != bad {
			t.Fatalf("phase %v result=(%+v,%v)", phase, got, err)
		}
	}
}

func TestWakeRequiresParkedTarget(t *testing.T) {
	state, _ := New(3)
	for _, target := range []uint8{2, 3} {
		got, err := Apply(state, Command{Actor: 1, Action: Wake, Target: target})
		if err != ErrTargetPhase || got != state {
			t.Fatalf("target %d result=(%+v,%v)", target, got, err)
		}
	}
}

func TestExhaustiveFourTaskStatesAndCommandsAgainstIndependentModel(t *testing.T) {
	const count = uint8(4)
	initial, err := New(count)
	if err != nil {
		t.Fatal(err)
	}
	modelInitial, _ := modelNew(count)
	type pair struct {
		model modelState
		state State
	}
	queue := []pair{{model: modelInitial, state: initial}}
	seen := map[string]bool{modelKey(modelInitial): true}
	decisions := 0
	for cursor := 0; cursor < len(queue); cursor++ {
		current := queue[cursor]
		if snapshot := Snapshot(current.state); !reflect.DeepEqual(snapshot, modelTasks(current.model)) {
			t.Fatalf("state %q snapshot=%v want=%v", modelKey(current.model), snapshot, modelTasks(current.model))
		}
		for action := uint8(0); action <= uint8(Finish)+1; action++ {
			for actor := uint8(0); actor <= count+1; actor++ {
				for target := uint8(0); target <= count+1; target++ {
					command := Command{Actor: actor, Action: Action(action), Target: target}
					want, wantErr := modelApply(current.model, command)
					got, gotErr := Apply(current.state, command)
					decisions++
					if gotErr != wantErr || got != (State{count: want.count, phases: want.phases}) {
						t.Fatalf("state=%q command=%+v got=(%+v,%v) want=(%+v,%v)", modelKey(current.model), command, got, gotErr, want, wantErr)
					}
					if gotErr == nil {
						key := modelKey(want)
						if !seen[key] {
							seen[key] = true
							queue = append(queue, pair{model: want, state: got})
						}
					}
				}
			}
		}
	}
	if len(seen) != 81 {
		t.Fatalf("reachable four-task states=%d, want 81", len(seen))
	}
	if decisions != 81*6*6*6 {
		t.Fatalf("checked %d state/command decisions", decisions)
	}
}

func FuzzReplayCommandSequence(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte{3, 1, 2, 0, 2, 3, 1, 3, 4, 0})
	f.Add(bytes.Repeat([]byte{255, 0, 4, 3, 2, 1}, 32))
	f.Fuzz(func(t *testing.T, input []byte) {
		count := uint8(1)
		if len(input) != 0 {
			count = input[0]%4 + 1
		}
		state, err := New(count)
		if err != nil {
			t.Fatal(err)
		}
		model, _ := modelNew(count)
		limit := len(input)
		if limit > 1+256*3 {
			limit = 1 + 256*3
		}
		for offset := 1; offset+2 < limit; offset += 3 {
			command := Command{
				Actor:  input[offset] % (count + 2),
				Action: Action(input[offset+1] % (uint8(Finish) + 2)),
				Target: input[offset+2] % (count + 2),
			}
			want, wantErr := modelApply(model, command)
			got, gotErr := Apply(state, command)
			if gotErr != wantErr || !reflect.DeepEqual(Snapshot(got), modelTasks(want)) {
				t.Fatalf("offset=%d command=%+v got=(%v,%v) want=(%v,%v)", offset, command, Snapshot(got), gotErr, modelTasks(want), wantErr)
			}
			state = got
			model = want
		}
	})
}
