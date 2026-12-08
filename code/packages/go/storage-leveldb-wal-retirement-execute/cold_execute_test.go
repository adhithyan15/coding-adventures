package storageleveldbwalretirementexecute

import (
	"errors"
	"fmt"
	"io/fs"
	"reflect"
	"testing"

	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcoldcleanupplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-cold-cleanup-plan"
)

func coldInput(names ...string) storageleveldbwalcoldcleanupplan.Input {
	return storageleveldbwalcoldcleanupplan.Input{ObservedNames: names, LogNumber: 5, PrevLogNumber: 3}
}

type scriptedColdEffects struct {
	removeCalls []string
	syncCalls   int
	remove      func(string, int) error
	sync        func(int) error
}

func (effects *scriptedColdEffects) RemoveObservedWAL(name string) error {
	effects.removeCalls = append(effects.removeCalls, name)
	if effects.remove != nil {
		return effects.remove(name, len(effects.removeCalls)-1)
	}
	return nil
}

func (effects *scriptedColdEffects) Sync() error {
	effects.syncCalls++
	if effects.sync != nil {
		return effects.sync(effects.syncCalls - 1)
	}
	return nil
}

func TestExecuteColdRemovesExactAliasesAndZeroInOrder(t *testing.T) {
	input := coldInput("4.log", "000004.log", "000000.log", "000003.log", "000005.log", "000007.log", "CURRENT")
	before := append([]string(nil), input.ObservedNames...)
	effects := &scriptedColdEffects{}
	receipt, err := ExecuteCold(input, effects)
	if err != nil {
		t.Fatal(err)
	}
	wantAttempts := []Attempt{
		{Log: storageleveldbwalcatalog.Log{Number: 0, Name: "000000.log"}, Disposition: DispositionRemoved},
		{Log: storageleveldbwalcatalog.Log{Number: 4, Name: "000004.log"}, Disposition: DispositionRemoved},
		{Log: storageleveldbwalcatalog.Log{Number: 4, Name: "4.log"}, Disposition: DispositionRemoved},
	}
	if !reflect.DeepEqual(receipt.Attempts, wantAttempts) || receipt.Stage != StageDurable {
		t.Fatalf("receipt=%+v want=%+v", receipt, wantAttempts)
	}
	if !reflect.DeepEqual(effects.removeCalls, []string{"000000.log", "000004.log", "4.log"}) || effects.syncCalls != 1 {
		t.Fatalf("calls=%v sync=%d", effects.removeCalls, effects.syncCalls)
	}
	if !reflect.DeepEqual(input.ObservedNames, before) {
		t.Fatalf("input mutated: %q", input.ObservedNames)
	}
}

func TestExecuteColdSelectedAliasRefusalPrecedesCallbacks(t *testing.T) {
	effects := &scriptedColdEffects{}
	receipt, err := ExecuteCold(coldInput("5.log", "000005.log", "4.log"), effects)
	if err != storageleveldbwalcatalog.ErrDuplicateLogNumber || !reflect.DeepEqual(receipt, Receipt{}) {
		t.Fatalf("selected alias result=(%+v,%v)", receipt, err)
	}
	if len(effects.removeCalls) != 0 || effects.syncCalls != 0 {
		t.Fatalf("refusal had effects: calls=%v sync=%d", effects.removeCalls, effects.syncCalls)
	}
}

func TestExecuteColdRawErrorStopsAndSameProjectionRetries(t *testing.T) {
	input := coldInput("1.log", "2.log", "4.log", "5.log")
	injected := errors.New("cold unlink uncertain")
	effects := &scriptedColdEffects{remove: func(_ string, index int) error {
		if index == 1 {
			return injected
		}
		return nil
	}}
	receipt, err := ExecuteCold(input, effects)
	if err != injected || receipt.Stage != StageRemovalsIncomplete || len(receipt.Attempts) != 2 || receipt.Attempts[1].Disposition != DispositionUncertain {
		t.Fatalf("first=(%+v,%v)", receipt, err)
	}
	if effects.syncCalls != 0 || !reflect.DeepEqual(effects.removeCalls, []string{"1.log", "2.log"}) {
		t.Fatalf("first callbacks=%v sync=%d", effects.removeCalls, effects.syncCalls)
	}

	retry := &scriptedColdEffects{remove: func(string, int) error { return fmt.Errorf("missing on retry: %w", fs.ErrNotExist) }}
	receipt, err = ExecuteCold(input, retry)
	if err != nil || receipt.Stage != StageDurable || retry.syncCalls != 1 || len(receipt.Attempts) != 3 {
		t.Fatalf("retry=(%+v,%v) sync=%d", receipt, err, retry.syncCalls)
	}
	for _, attempt := range receipt.Attempts {
		if attempt.Disposition != DispositionAbsent {
			t.Fatalf("retry attempt=%+v", attempt)
		}
	}
}

func TestExecuteColdSyncsAnAllAbsentPassAndEmptyPlanSkipsNilEffects(t *testing.T) {
	effects := &scriptedColdEffects{remove: func(string, int) error { return fs.ErrNotExist }}
	receipt, err := ExecuteCold(coldInput("1.log", "4.log", "5.log"), effects)
	if err != nil || receipt.Stage != StageDurable || effects.syncCalls != 1 {
		t.Fatalf("all absent=(%+v,%v) sync=%d", receipt, err, effects.syncCalls)
	}
	empty, err := ExecuteCold(coldInput("5.log", "6.log"), nil)
	if err != nil || empty.Stage != StageNoEffects || len(empty.Attempts) != 0 {
		t.Fatalf("empty=(%+v,%v)", empty, err)
	}
	var typedNil *scriptedColdEffects
	if none, err := ExecuteCold(coldInput("1.log"), typedNil); err != ErrNilEffects || !reflect.DeepEqual(none, Receipt{}) {
		t.Fatalf("typed nil=(%+v,%v)", none, err)
	}
}

func TestExecuteColdModelsRetryAfterEveryEffectCut(t *testing.T) {
	input := coldInput("1.log", "2.log", "5.log")
	for _, scenario := range []struct {
		name  string
		setup func(*failureModel)
	}{
		{"first-remove-before", func(model *failureModel) { model.removeFailure = 0 }},
		{"first-remove-after", func(model *failureModel) { model.removeFailure, model.removeAfter = 0, true }},
		{"second-remove-before", func(model *failureModel) { model.removeFailure = 1 }},
		{"second-remove-after", func(model *failureModel) { model.removeFailure, model.removeAfter = 1, true }},
		{"sync-not-durable", func(model *failureModel) { model.syncFailure = true }},
		{"sync-durable-lost-ack", func(model *failureModel) { model.syncFailure, model.syncAfter = true, true }},
	} {
		t.Run(scenario.name, func(t *testing.T) {
			model := newFailureModel("1.log", "2.log", "5.log")
			scenario.setup(model)
			if _, err := ExecuteCold(input, coldFailureAdapter{model}); err == nil {
				t.Fatal("expected injected effect failure")
			}
			model.powerLoss()
			receipt, err := ExecuteCold(input, coldFailureAdapter{model})
			if err != nil || receipt.Stage != StageDurable {
				t.Fatalf("retry=(%+v,%v)", receipt, err)
			}
			if model.durable["1.log"] || model.durable["2.log"] || !model.durable["5.log"] {
				t.Fatalf("durable names=%v", model.durable)
			}
		})
	}
}

type coldFailureAdapter struct{ model *failureModel }

func (adapter coldFailureAdapter) RemoveObservedWAL(name string) error {
	return adapter.model.RemoveWAL(name)
}

func (adapter coldFailureAdapter) Sync() error { return adapter.model.Sync() }

func FuzzExecuteColdBoundedPartitionsAndCuts(f *testing.F) {
	f.Add([]byte{5, 3, 2, 4, 10, 0})
	f.Add([]byte{0, 0, 0, 1, 255, 254})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 80 {
			data = data[:80]
		}
		minimum, previous := uint64(0), uint64(0)
		if len(data) > 0 {
			minimum = uint64(data[0])
		}
		if len(data) > 1 {
			previous = uint64(data[1])
		}
		names := make([]string, 0, len(data)*2)
		for _, value := range data[min(2, len(data)):] {
			number := uint64(value >> 1)
			name := fmt.Sprintf("%06d.log", number)
			names = append(names, name)
			if value&1 != 0 {
				names = append(names, "0"+name)
			}
		}
		input := storageleveldbwalcoldcleanupplan.Input{ObservedNames: names, LogNumber: minimum, PrevLogNumber: previous}
		plan, planErr := storageleveldbwalcoldcleanupplan.Compose(input)
		effects := &scriptedColdEffects{}
		receipt, err := ExecuteCold(input, effects)
		if planErr != nil {
			if err != planErr || !reflect.DeepEqual(receipt, Receipt{}) || len(effects.removeCalls) != 0 || effects.syncCalls != 0 {
				t.Fatalf("refusal plan=%v result=(%+v,%v) calls=%v sync=%d", planErr, receipt, err, effects.removeCalls, effects.syncCalls)
			}
			return
		}
		var want []string
		for _, log := range plan.Obsolete {
			want = append(want, log.Name)
		}
		if !reflect.DeepEqual(effects.removeCalls, want) {
			t.Fatalf("calls=%v want=%v", effects.removeCalls, want)
		}
		if len(want) == 0 {
			if receipt.Stage != StageNoEffects || effects.syncCalls != 0 {
				t.Fatalf("empty=(%+v) sync=%d", receipt, effects.syncCalls)
			}
		} else if receipt.Stage != StageDurable || effects.syncCalls != 1 || len(receipt.Attempts) != len(want) {
			t.Fatalf("nonempty=(%+v) sync=%d", receipt, effects.syncCalls)
		}
	})
}
