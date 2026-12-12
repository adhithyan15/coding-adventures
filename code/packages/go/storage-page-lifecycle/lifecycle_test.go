package storagepagelifecycle

import (
	"encoding/binary"
	"errors"
	"testing"
)

const modelCeiling uint64 = 9_007_199_254_740_991

func modelApply(state State, command Command) (State, error) {
	phase := uint8(state.Phase)
	action := uint8(command.Action)
	if err := modelValidate(state); err != nil {
		return state, err
	}
	if action == 0 || action > 4 {
		return state, ErrAction
	}
	if state.Generation != command.ExpectedGeneration {
		return state, ErrGeneration
	}
	allowed := false
	switch action {
	case 1:
		allowed = phase == 0 || phase == 4
	case 2:
		allowed = phase == 1
	case 3:
		allowed = phase == 2
	case 4:
		allowed = phase == 3
	}
	if !allowed {
		return state, ErrTransition
	}
	if action == 3 {
		if command.Epoch == 0 || command.Epoch > modelCeiling || command.CommitLSN == 0 || command.CommitLSN > modelCeiling {
			return state, ErrBoundary
		}
	} else if command.Epoch != 0 || command.CommitLSN != 0 {
		return state, ErrBoundary
	}
	if action == 1 && phase == 4 && state.Generation == modelCeiling {
		return state, ErrGenerationExhausted
	}
	switch action {
	case 1:
		return State{Phase: Phase(1), Generation: state.Generation + 1}, nil
	case 2:
		return State{Phase: Phase(2), Generation: state.Generation}, nil
	case 3:
		return State{Phase: Phase(3), Generation: state.Generation, Epoch: command.Epoch, CommitLSN: command.CommitLSN}, nil
	default:
		return State{Phase: Phase(4), Generation: state.Generation}, nil
	}
}

func modelValidate(state State) error {
	phase := uint8(state.Phase)
	valid := false
	switch phase {
	case 0:
		valid = state == (State{})
	case 1, 2, 4:
		valid = state.Generation >= 1 && state.Generation <= modelCeiling && state.Epoch == 0 && state.CommitLSN == 0
	case 3:
		valid = state.Generation >= 1 && state.Generation <= modelCeiling &&
			state.Epoch >= 1 && state.Epoch <= modelCeiling && state.CommitLSN >= 1 && state.CommitLSN <= modelCeiling
	}
	if !valid {
		return ErrState
	}
	return nil
}

func TestFiniteStateAndCommandProductMatchesIndependentOracle(t *testing.T) {
	values := []uint64{0, 1, modelCeiling, modelCeiling + 1}
	states := make([]State, 0, 7*len(values)*len(values)*len(values))
	for phase := uint8(0); phase <= 6; phase++ {
		for _, generation := range values {
			for _, epoch := range values {
				for _, rank := range values {
					states = append(states, State{Phase: Phase(phase), Generation: generation, Epoch: epoch, CommitLSN: rank})
				}
			}
		}
	}
	commands := make([]Command, 0, 6*len(values)*len(values)*len(values))
	for action := uint8(0); action <= 5; action++ {
		for _, expected := range values {
			for _, epoch := range values {
				for _, rank := range values {
					commands = append(commands, Command{Action: Action(action), ExpectedGeneration: expected, Epoch: epoch, CommitLSN: rank})
				}
			}
		}
	}
	for stateIndex, state := range states {
		for commandIndex, command := range commands {
			gotState, gotErr := Apply(state, command)
			wantState, wantErr := modelApply(state, command)
			if gotState != wantState || errorIdentity(gotErr) != errorIdentity(wantErr) {
				t.Fatalf("state[%d]=%+v command[%d]=%+v got=(%+v,%v) want=(%+v,%v)", stateIndex, state, commandIndex, command, gotState, gotErr, wantState, wantErr)
			}
			if gotErr != nil && gotState != state {
				t.Fatalf("refusal changed state[%d]: %+v -> %+v", stateIndex, state, gotState)
			}
		}
	}
}

func TestValidateMatchesIndependentFiniteStateModel(t *testing.T) {
	values := []uint64{0, 1, modelCeiling, modelCeiling + 1}
	for phase := uint8(0); phase <= 6; phase++ {
		for _, generation := range values {
			for _, epoch := range values {
				for _, rank := range values {
					state := State{Phase: Phase(phase), Generation: generation, Epoch: epoch, CommitLSN: rank}
					wantErr := modelValidate(state)
					gotErr := Validate(state)
					wantIdentity := errorIdentity(wantErr)
					if errorIdentity(gotErr) != wantIdentity {
						t.Fatalf("Validate(%+v)=%v, want %v", state, gotErr, wantIdentity)
					}
				}
			}
		}
	}
}

func errorIdentity(err error) error {
	for _, candidate := range []error{ErrState, ErrAction, ErrGeneration, ErrTransition, ErrBoundary, ErrGenerationExhausted} {
		if errors.Is(err, candidate) {
			return candidate
		}
	}
	return nil
}

func TestRefusalPrecedenceUsesOriginalStateAndCommand(t *testing.T) {
	testCases := []struct {
		name    string
		state   State
		command Command
		want    error
	}{
		{"state before action", State{Phase: Reserved, Generation: 0}, Command{Action: 99, ExpectedGeneration: 1}, ErrState},
		{"action before generation", State{Phase: Reserved, Generation: 2}, Command{Action: 99, ExpectedGeneration: 1}, ErrAction},
		{"generation before source and boundary", State{Phase: Reusable, Generation: 2}, Command{Action: Link, ExpectedGeneration: 1, Epoch: 1}, ErrGeneration},
		{"source before boundary", State{Phase: Live, Generation: 2}, Command{Action: Link, ExpectedGeneration: 2, Epoch: 1}, ErrTransition},
		{"boundary before exhaustion", State{Phase: Reusable, Generation: modelCeiling}, Command{Action: Reserve, ExpectedGeneration: modelCeiling, Epoch: 1}, ErrBoundary},
		{"exhaustion after valid boundary", State{Phase: Reusable, Generation: modelCeiling}, Command{Action: Reserve, ExpectedGeneration: modelCeiling}, ErrGenerationExhausted},
	}
	for _, test := range testCases {
		t.Run(test.name, func(t *testing.T) {
			got, err := Apply(test.state, test.command)
			if got != test.state || !errors.Is(err, test.want) {
				t.Fatalf("Apply=(%+v,%v), want original %+v and %v", got, err, test.state, test.want)
			}
		})
	}
}

func TestRepeatedReserveLinkRetireReuseAndStalePriorGeneration(t *testing.T) {
	state := State{}
	for generation := uint64(1); generation <= 6; generation++ {
		var err error
		state, err = Apply(state, Command{Action: Reserve, ExpectedGeneration: state.Generation})
		if err != nil || state != (State{Phase: Reserved, Generation: generation}) {
			t.Fatalf("generation %d reserve=(%+v,%v)", generation, state, err)
		}
		state, err = Apply(state, Command{Action: Link, ExpectedGeneration: generation})
		if err != nil || state != (State{Phase: Live, Generation: generation}) {
			t.Fatalf("generation %d link=(%+v,%v)", generation, state, err)
		}
		state, err = Apply(state, Command{Action: Retire, ExpectedGeneration: generation, Epoch: generation + 10, CommitLSN: generation + 20})
		if err != nil || state != (State{Phase: Retired, Generation: generation, Epoch: generation + 10, CommitLSN: generation + 20}) {
			t.Fatalf("generation %d retire=(%+v,%v)", generation, state, err)
		}
		state, err = Apply(state, Command{Action: MakeReusable, ExpectedGeneration: generation})
		if err != nil || state != (State{Phase: Reusable, Generation: generation}) {
			t.Fatalf("generation %d reusable=(%+v,%v)", generation, state, err)
		}
		if generation < 6 {
			stale, staleErr := Apply(state, Command{Action: Reserve, ExpectedGeneration: generation - 1})
			if stale != state || !errors.Is(staleErr, ErrGeneration) {
				t.Fatalf("generation %d stale reservation=(%+v,%v)", generation, stale, staleErr)
			}
		}
	}
}

func TestPortableGenerationEpochAndRankBoundaries(t *testing.T) {
	reserved := State{Phase: Reserved, Generation: modelCeiling}
	live, err := Apply(reserved, Command{Action: Link, ExpectedGeneration: modelCeiling})
	if err != nil || live != (State{Phase: Live, Generation: modelCeiling}) {
		t.Fatalf("max-generation link=(%+v,%v)", live, err)
	}
	retired, err := Apply(live, Command{Action: Retire, ExpectedGeneration: modelCeiling, Epoch: modelCeiling, CommitLSN: modelCeiling})
	if err != nil || retired != (State{Phase: Retired, Generation: modelCeiling, Epoch: modelCeiling, CommitLSN: modelCeiling}) {
		t.Fatalf("max portable retirement=(%+v,%v)", retired, err)
	}
	reusable, err := Apply(retired, Command{Action: MakeReusable, ExpectedGeneration: modelCeiling})
	if err != nil || reusable != (State{Phase: Reusable, Generation: modelCeiling}) {
		t.Fatalf("max-generation reusable=(%+v,%v)", reusable, err)
	}
	for _, field := range []string{"epoch", "rank"} {
		command := Command{Action: Retire, ExpectedGeneration: 1, Epoch: 1, CommitLSN: 1}
		if field == "epoch" {
			command.Epoch = modelCeiling + 1
		} else {
			command.CommitLSN = modelCeiling + 1
		}
		state := State{Phase: Live, Generation: 1}
		if got, err := Apply(state, command); got != state || !errors.Is(err, ErrBoundary) {
			t.Fatalf("oversized %s=(%+v,%v)", field, got, err)
		}
	}
}

func TestStaleGenerationCannotReserveAcrossReuse(t *testing.T) {
	state := State{Phase: Reusable, Generation: 1}
	got, err := Apply(state, Command{Action: Reserve, ExpectedGeneration: 0})
	if got != state || !errors.Is(err, ErrGeneration) {
		t.Fatalf("stale reserve=(%+v,%v), want ErrGeneration", got, err)
	}
}

func TestReserveAtPortableCeilingRefusesWithoutChangingState(t *testing.T) {
	state := State{Phase: Reusable, Generation: modelCeiling}
	got, err := Apply(state, Command{Action: Reserve, ExpectedGeneration: modelCeiling})
	if got != state || !errors.Is(err, ErrGenerationExhausted) {
		t.Fatalf("ceiling reserve=(%+v,%v), want ErrGenerationExhausted", got, err)
	}
}

func encodeFuzzCase(state State, command Command) []byte {
	result := make([]byte, 50)
	result[0] = byte(state.Phase)
	for index, value := range []uint64{state.Generation, state.Epoch, state.CommitLSN, command.ExpectedGeneration, command.Epoch, command.CommitLSN} {
		binary.LittleEndian.PutUint64(result[1+index*8:], value)
	}
	result[49] = byte(command.Action)
	return result
}

func decodeFuzzCase(input []byte) (State, Command) {
	if len(input) < 50 {
		padded := make([]byte, 50)
		copy(padded, input)
		input = padded
	}
	state := State{
		Phase:      Phase(input[0]),
		Generation: binary.LittleEndian.Uint64(input[1:9]),
		Epoch:      binary.LittleEndian.Uint64(input[9:17]),
		CommitLSN:  binary.LittleEndian.Uint64(input[17:25]),
	}
	command := Command{
		ExpectedGeneration: binary.LittleEndian.Uint64(input[25:33]),
		Epoch:              binary.LittleEndian.Uint64(input[33:41]),
		CommitLSN:          binary.LittleEndian.Uint64(input[41:49]),
		Action:             Action(input[49]),
	}
	return state, command
}

func FuzzApplyAgainstIndependentModel(f *testing.F) {
	seeds := []struct {
		state State
		cmd   Command
	}{
		{State{}, Command{Action: Reserve}},
		{State{Phase: Reserved, Generation: 1}, Command{Action: Link, ExpectedGeneration: 1}},
		{State{Phase: Live, Generation: 1}, Command{Action: Retire, ExpectedGeneration: 1, Epoch: 1, CommitLSN: 1}},
		{State{Phase: Retired, Generation: 1, Epoch: 1, CommitLSN: 1}, Command{Action: MakeReusable, ExpectedGeneration: 1}},
		{State{Phase: Reusable, Generation: modelCeiling}, Command{Action: Reserve, ExpectedGeneration: modelCeiling}},
		{State{Phase: Live, Generation: ^uint64(0)}, Command{Action: Retire, ExpectedGeneration: ^uint64(0)}},
	}
	for _, seed := range seeds {
		f.Add(encodeFuzzCase(seed.state, seed.cmd))
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 256 {
			t.Skip()
		}
		state, command := decodeFuzzCase(input)
		got, gotErr := Apply(state, command)
		want, wantErr := modelApply(state, command)
		if got != want || errorIdentity(gotErr) != errorIdentity(wantErr) {
			t.Fatalf("input=%x state=%+v command=%+v got=(%+v,%v) want=(%+v,%v)", input, state, command, got, gotErr, want, wantErr)
		}
		if gotErr != nil && got != state {
			t.Fatalf("refusal changed input state=%+v output=%+v err=%v", state, got, gotErr)
		}
	})
}
