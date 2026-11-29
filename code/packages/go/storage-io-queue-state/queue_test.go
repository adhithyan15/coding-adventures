package storageioqueuestate

import (
	"errors"
	"reflect"
	"testing"
)

type modelState struct {
	depth   int
	pending []uint64
	active  []uint64
}

type command struct {
	kind uint8
	id   uint64
}

const (
	submitCommand uint8 = iota + 1
	dispatchCommand
	completeCommand
)

func TestNewBoundariesAndZeroStatePrecedence(t *testing.T) {
	for _, depth := range []int{-1, 0, MaxDepth + 1, MaxDepth * 100} {
		if state, err := New(depth); err != ErrDepth || state != (State{}) {
			t.Fatalf("New(%d)=(%+v,%v), want zero/ErrDepth", depth, state, err)
		}
	}
	for _, depth := range []int{1, MaxDepth} {
		state, err := New(depth)
		if err != nil || int(state.depth) != depth || !validState(state) {
			t.Fatalf("New(%d)=(%+v,%v)", depth, state, err)
		}
	}
	var zero State
	if next, err := Submit(zero, 0); err != ErrState || next != zero {
		t.Fatalf("zero Submit=(%+v,%v), want exact zero/ErrState", next, err)
	}
	if next, id, err := Dispatch(zero); err != ErrState || id != 0 || next != zero {
		t.Fatalf("zero Dispatch=(%+v,%d,%v), want exact zero/zero/ErrState", next, id, err)
	}
	if next, err := Complete(zero, 0); err != ErrState || next != zero {
		t.Fatalf("zero Complete=(%+v,%v), want exact zero/ErrState", next, err)
	}
	if view, err := Snapshot(zero); err != ErrState || !reflect.DeepEqual(view, View{}) {
		t.Fatalf("zero Snapshot=(%+v,%v), want zero/ErrState", view, err)
	}
	malformed := State{depth: 1, pendingCount: 1}
	if next, err := Submit(malformed, 0); err != ErrState || next != malformed {
		t.Fatalf("malformed state did not precede request validation: %+v %v", next, err)
	}
	for index, invalid := range []State{
		{depth: MaxDepth + 1},
		{depth: 1, pendingCount: 2},
		{depth: 1, activeCount: 2},
		{depth: 1, pendingCount: 1, activeCount: 1, pending: [MaxDepth]uint64{1}, active: [MaxDepth]uint64{2}},
		{depth: 2, pendingCount: 1, pending: [MaxDepth]uint64{maxRequestID + 1}},
		{depth: 2, pendingCount: 2, pending: [MaxDepth]uint64{1, 1}},
		{depth: 2, activeCount: 2, active: [MaxDepth]uint64{1, 1}},
		{depth: 2, pendingCount: 1, activeCount: 1, pending: [MaxDepth]uint64{1}, active: [MaxDepth]uint64{1}},
		{depth: 1, pending: [MaxDepth]uint64{0, 1}},
		{depth: 1, active: [MaxDepth]uint64{0, 1}},
	} {
		if !errors.Is(mustSubmit(invalid), ErrState) {
			t.Fatalf("malformed state %d was accepted", index)
		}
	}
}

func mustSubmit(state State) error {
	_, err := Submit(state, 1)
	return err
}

func TestBoundedFIFOAndOutOfOrderCompletion(t *testing.T) {
	state, err := New(4)
	if err != nil {
		t.Fatal(err)
	}
	original := state
	for _, id := range []uint64{11, 22, 33, 44} {
		state, err = Submit(state, id)
		if err != nil {
			t.Fatal(err)
		}
	}
	if original.pendingCount != 0 || original.activeCount != 0 {
		t.Fatal("Submit mutated an earlier state value")
	}
	if next, err := Submit(state, 55); err != ErrFull || next != state {
		t.Fatalf("full Submit=(%+v,%v), want exact prior state/ErrFull", next, err)
	}
	for _, want := range []uint64{11, 22, 33, 44} {
		var id uint64
		state, id, err = Dispatch(state)
		if err != nil || id != want {
			t.Fatalf("Dispatch=(%+v,%d,%v), want ID %d", state, id, err, want)
		}
	}
	if view, err := Snapshot(state); err != nil || view.Pending != nil || !reflect.DeepEqual(view.Active, []uint64{11, 22, 33, 44}) {
		t.Fatalf("active snapshot=(%+v,%v)", view, err)
	}
	state, err = Complete(state, 22)
	if err != nil {
		t.Fatal(err)
	}
	state, err = Complete(state, 44)
	if err != nil {
		t.Fatal(err)
	}
	state, err = Submit(state, 22)
	if err != nil {
		t.Fatalf("completed ID was not reusable: %v", err)
	}
	view, err := Snapshot(state)
	if err != nil || !reflect.DeepEqual(view.Active, []uint64{11, 33}) || !reflect.DeepEqual(view.Pending, []uint64{22}) {
		t.Fatalf("out-of-order completion snapshot=(%+v,%v)", view, err)
	}
	for _, want := range []uint64{22} {
		var got uint64
		state, got, err = Dispatch(state)
		if err != nil || got != want {
			t.Fatalf("reused ID dispatch=(%d,%v), want %d", got, err, want)
		}
	}
	view, err = Snapshot(state)
	if err != nil || !reflect.DeepEqual(view.Active, []uint64{11, 33, 22}) || view.Pending != nil {
		t.Fatalf("dispatch order after reuse=(%+v,%v)", view, err)
	}
}

func TestValidationPrecedenceAndRefusalPreservation(t *testing.T) {
	state, _ := New(2)
	state, _ = Submit(state, 1)
	state, _, _ = Dispatch(state)
	state, _ = Submit(state, 2)
	if next, err := Submit(state, 0); err != ErrRequestID || next != state {
		t.Fatalf("invalid ID before full=(%+v,%v)", next, err)
	}
	if next, err := Submit(state, 1); err != ErrDuplicate || next != state {
		t.Fatalf("duplicate active before full=(%+v,%v)", next, err)
	}
	if next, err := Submit(state, 3); err != ErrFull || next != state {
		t.Fatalf("full Submit=(%+v,%v)", next, err)
	}
	if next, err := Complete(state, 0); err != ErrRequestID || next != state {
		t.Fatalf("invalid Complete ID=(%+v,%v)", next, err)
	}
	if next, err := Complete(state, 3); err != ErrNotActive || next != state {
		t.Fatalf("nonactive Complete=(%+v,%v)", next, err)
	}
	state, id, err := Dispatch(state)
	if err != nil || id != 2 {
		t.Fatalf("remaining FIFO dispatch=(%+v,%d,%v)", state, id, err)
	}
	if next, id, err := Dispatch(state); err != ErrNoPending || id != 0 || next != state {
		t.Fatalf("empty Dispatch=(%+v,%d,%v)", next, id, err)
	}
	if next, err := Submit(state, maxRequestID+1); err != ErrRequestID || next != state {
		t.Fatalf("large request ID=(%+v,%v)", next, err)
	}
	state, err = Complete(state, 1)
	if err != nil {
		t.Fatal(err)
	}
	state, err = Submit(state, maxRequestID)
	if err != nil {
		t.Fatalf("portable max request ID refused: %v", err)
	}
	if !validState(state) {
		t.Fatal("valid boundary transition produced malformed state")
	}
}

func TestSnapshotIsDetachedAndEmptyListsAreNil(t *testing.T) {
	state, err := New(3)
	if err != nil {
		t.Fatal(err)
	}
	empty, err := Snapshot(state)
	if err != nil || empty.Depth != 3 || empty.Pending != nil || empty.Active != nil {
		t.Fatalf("empty snapshot=(%+v,%v)", empty, err)
	}
	state, _ = Submit(state, 101)
	state, _ = Submit(state, 202)
	state, _, _ = Dispatch(state)
	view, err := Snapshot(state)
	if err != nil {
		t.Fatal(err)
	}
	view.Pending[0] = 999
	view.Active[0] = 999
	after, err := Snapshot(state)
	if err != nil || !reflect.DeepEqual(after.Pending, []uint64{202}) || !reflect.DeepEqual(after.Active, []uint64{101}) {
		t.Fatalf("Snapshot aliases state: %+v %v", after, err)
	}
	if state.pending[0] != 202 || state.active[0] != 101 {
		t.Fatal("mutating detached snapshot changed stored arrays")
	}
}

func TestExhaustiveShortHistoriesAgainstIndependentQueue(t *testing.T) {
	commands := []command{
		{kind: submitCommand, id: 1}, {kind: submitCommand, id: 2},
		{kind: submitCommand, id: 0}, {kind: submitCommand, id: maxRequestID + 1},
		{kind: dispatchCommand},
		{kind: completeCommand, id: 1}, {kind: completeCommand, id: 2}, {kind: completeCommand, id: 0},
	}
	for length := 0; length <= 5; length++ {
		sequence := make([]command, length)
		var visit func(int)
		visit = func(index int) {
			if index == len(sequence) {
				runModelHistory(t, sequence)
				return
			}
			for _, item := range commands {
				sequence[index] = item
				visit(index + 1)
			}
		}
		visit(0)
	}
}

func runModelHistory(t *testing.T, sequence []command) {
	t.Helper()
	state, err := New(2)
	if err != nil {
		t.Fatal(err)
	}
	model := modelState{depth: 2}
	for step, item := range sequence {
		before := state
		modelBefore := cloneModel(model)
		var gotID uint64
		var gotErr error
		switch item.kind {
		case submitCommand:
			state, gotErr = Submit(state, item.id)
			model, _ = modelSubmit(model, item.id)
		case dispatchCommand:
			state, gotID, gotErr = Dispatch(state)
			var want uint64
			model, want, _ = modelDispatch(model)
			if gotID != want {
				t.Fatalf("history %v step %d Dispatch ID=%d, model=%d", sequence, step, gotID, want)
			}
		case completeCommand:
			state, gotErr = Complete(state, item.id)
			model, _ = modelComplete(model, item.id)
		default:
			t.Fatalf("test command kind %d", item.kind)
		}
		wantErr := modelError(modelBefore, item)
		if !sameError(gotErr, wantErr) {
			t.Fatalf("history %v step %d error=%v, model=%v", sequence, step, gotErr, wantErr)
		}
		if gotErr != nil && state != before {
			t.Fatalf("history %v step %d refusal changed state", sequence, step)
		}
		if !stateMatchesModel(state, model) {
			t.Fatalf("history %v step %d state does not match model", sequence, step)
		}
	}
}

func modelSubmit(model modelState, id uint64) (modelState, error) {
	if id == 0 || id > maxRequestID {
		return model, ErrRequestID
	}
	if contains(model.pending, id) || contains(model.active, id) {
		return model, ErrDuplicate
	}
	if len(model.pending)+len(model.active) >= model.depth {
		return model, ErrFull
	}
	model.pending = append(model.pending, id)
	return model, nil
}

func modelDispatch(model modelState) (modelState, uint64, error) {
	if len(model.pending) == 0 {
		return model, 0, ErrNoPending
	}
	id := model.pending[0]
	model.pending = append([]uint64(nil), model.pending[1:]...)
	model.active = append(model.active, id)
	return model, id, nil
}

func modelComplete(model modelState, id uint64) (modelState, error) {
	if id == 0 || id > maxRequestID {
		return model, ErrRequestID
	}
	for index, active := range model.active {
		if active == id {
			model.active = append(model.active[:index], model.active[index+1:]...)
			if len(model.active) == 0 {
				model.active = nil
			}
			return model, nil
		}
	}
	return model, ErrNotActive
}

func modelError(before modelState, item command) error {
	if item.kind == submitCommand {
		_, err := modelSubmit(before, item.id)
		return err
	}
	if item.kind == dispatchCommand {
		_, _, err := modelDispatch(before)
		return err
	}
	_, err := modelComplete(before, item.id)
	return err
}

func stateMatchesModel(state State, model modelState) bool {
	view, err := Snapshot(state)
	return err == nil && view.Depth == model.depth && reflect.DeepEqual(view.Pending, model.pending) && reflect.DeepEqual(view.Active, model.active)
}

func contains(values []uint64, id uint64) bool {
	for _, value := range values {
		if value == id {
			return true
		}
	}
	return false
}

func cloneModel(model modelState) modelState {
	model.pending = append([]uint64(nil), model.pending...)
	model.active = append([]uint64(nil), model.active...)
	return model
}

func sameError(left, right error) bool {
	return (left == nil && right == nil) || errors.Is(left, right) && errors.Is(right, left)
}

func FuzzQueueCommandHistories(f *testing.F) {
	f.Add([]byte{1, 1, 2, 2, 3, 1, 2, 2})
	f.Add([]byte{2, 1, 3, 1, 1, 2, 3, 2, 2, 1})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 256 {
			input = input[:256]
		}
		sequence := make([]command, 0, len(input)/2)
		for index := 0; index+1 < len(input); index += 2 {
			kind := uint8(input[index]%3 + 1)
			id := uint64(input[index+1] % 5)
			sequence = append(sequence, command{kind: kind, id: id})
		}
		state, err := New(3)
		if err != nil {
			t.Fatal(err)
		}
		model := modelState{depth: 3}
		for _, item := range sequence {
			beforeState := state
			beforeModel := cloneModel(model)
			var gotErr error
			switch item.kind {
			case submitCommand:
				state, gotErr = Submit(state, item.id)
				model, _ = modelSubmit(model, item.id)
			case dispatchCommand:
				state, _, gotErr = Dispatch(state)
				model, _, _ = modelDispatch(model)
			case completeCommand:
				state, gotErr = Complete(state, item.id)
				model, _ = modelComplete(model, item.id)
			}
			wantErr := modelError(beforeModel, item)
			if !sameError(gotErr, wantErr) || gotErr != nil && state != beforeState || !stateMatchesModel(state, model) {
				t.Fatalf("fuzz command %+v got err/state=(%v,%+v), model err/state=(%v,%+v)", item, gotErr, state, wantErr, model)
			}
		}
	})
}

func TestDispatchesOldestPendingRequestControl(t *testing.T) {
	state, _ := New(2)
	state, _ = Submit(state, 10)
	state, _ = Submit(state, 20)
	next, id, err := Dispatch(state)
	if err != nil || id != 10 {
		t.Fatalf("dispatch selected ID %d, err=%v; want oldest 10", id, err)
	}
	view, err := Snapshot(next)
	if err != nil || !reflect.DeepEqual(view.Pending, []uint64{20}) || !reflect.DeepEqual(view.Active, []uint64{10}) {
		t.Fatalf("dispatch order not FIFO: %+v %v", view, err)
	}
}

func TestCapacityIncludesActiveRequestsControl(t *testing.T) {
	state, _ := New(1)
	state, _ = Submit(state, 7)
	state, _, _ = Dispatch(state)
	next, err := Submit(state, 8)
	if err != ErrFull || next != state {
		t.Fatalf("submit while active returned state=%+v err=%v; want exact prior state/ErrFull", next, err)
	}
}
