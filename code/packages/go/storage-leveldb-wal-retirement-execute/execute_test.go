package storageleveldbwalretirementexecute

import (
	"errors"
	"fmt"
	"io/fs"
	"reflect"
	"testing"

	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalretirementplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-plan"
)

func inputWithLogs(numbers ...uint64) storageleveldbwalretirementplan.Input {
	logs := make([]storageleveldbwalcatalog.Log, 0, len(numbers))
	for _, number := range numbers {
		logs = append(logs, storageleveldbwalcatalog.Log{Number: number, Name: fmt.Sprintf("%06d.log", number)})
	}
	active := uint64(10)
	return storageleveldbwalretirementplan.Input{
		RetirementLogs:       logs,
		SealedSequence:       20,
		ActiveWAL:            active,
		Prior:                storageleveldbversionscalars.Counters{NextFileNumber: active, LogNumber: active - 1, PrevLogNumber: 0, LastSequence: 18},
		Committed:            storageleveldbversionscalars.Counters{NextFileNumber: active + 1, LogNumber: active, PrevLogNumber: 0, LastSequence: 20},
		MetadataAcknowledged: true,
		VersionInstalled:     true,
	}
}

type scriptedEffects struct {
	removeCalls []string
	syncCalls   int
	remove      func(string, int) error
	sync        func(int) error
}

func (effects *scriptedEffects) RemoveWAL(name string) error {
	effects.removeCalls = append(effects.removeCalls, name)
	if effects.remove != nil {
		return effects.remove(name, len(effects.removeCalls)-1)
	}
	return nil
}

func (effects *scriptedEffects) Sync() error {
	effects.syncCalls++
	if effects.sync != nil {
		return effects.sync(effects.syncCalls - 1)
	}
	return nil
}

func TestExecuteRemovesInOrderThenSyncsOnce(t *testing.T) {
	input := inputWithLogs(3, 4, 7, 9)
	input.ActiveWAL = 8
	input.Prior.LogNumber = 7
	input.Committed.LogNumber = 8
	input.Committed.PrevLogNumber = 4
	device := &scriptedEffects{remove: func(_ string, index int) error {
		if index == 0 {
			return fmt.Errorf("wrapped absence: %w", fs.ErrNotExist)
		}
		return nil
	}}
	receipt, err := Execute(input, device)
	if err != nil {
		t.Fatal(err)
	}
	want := []Attempt{
		{Log: storageleveldbwalcatalog.Log{Number: 3, Name: "000003.log"}, Disposition: DispositionAbsent},
		{Log: storageleveldbwalcatalog.Log{Number: 7, Name: "000007.log"}, Disposition: DispositionRemoved},
	}
	if !reflect.DeepEqual(receipt.Attempts, want) || receipt.Stage != StageDurable {
		t.Fatalf("receipt=%+v, want %+v and durable", receipt, want)
	}
	if !reflect.DeepEqual(device.removeCalls, []string{"000003.log", "000007.log"}) || device.syncCalls != 1 {
		t.Fatalf("effects removals=%v syncs=%d", device.removeCalls, device.syncCalls)
	}
}

func TestExecuteRemovalErrorStopsWithoutSyncAndPreservesError(t *testing.T) {
	injected := errors.New("remove outcome unknown")
	device := &scriptedEffects{remove: func(_ string, index int) error {
		if index == 1 {
			return injected
		}
		return nil
	}}
	receipt, err := Execute(inputWithLogs(3, 7, 8), device)
	if err != injected {
		t.Fatalf("error=%v, want exact injected error", err)
	}
	if receipt.Stage != StageRemovalsIncomplete || len(receipt.Attempts) != 2 || receipt.Attempts[1].Disposition != DispositionUncertain {
		t.Fatalf("receipt=%+v, want uncertain second attempt", receipt)
	}
	if !reflect.DeepEqual(device.removeCalls, []string{"000003.log", "000007.log"}) || device.syncCalls != 0 {
		t.Fatalf("effects removals=%v syncs=%d", device.removeCalls, device.syncCalls)
	}
}

func TestExecuteSyncErrorIsExactAndRetrySyncsAlreadyAbsentNames(t *testing.T) {
	input := inputWithLogs(3, 7)
	injected := errors.New("directory sync lost acknowledgement")
	first := &scriptedEffects{sync: func(int) error { return injected }}
	receipt, err := Execute(input, first)
	if err != injected {
		t.Fatalf("error=%v, want exact injected error", err)
	}
	if receipt.Stage != StageDirectorySyncUncertain || len(receipt.Attempts) != 2 || first.syncCalls != 1 {
		t.Fatalf("uncertain receipt=%+v syncs=%d", receipt, first.syncCalls)
	}

	second := &scriptedEffects{remove: func(string, int) error { return fs.ErrNotExist }}
	retry, err := Execute(input, second)
	if err != nil {
		t.Fatal(err)
	}
	if retry.Stage != StageDurable || len(retry.Attempts) != 2 || second.syncCalls != 1 {
		t.Fatalf("retry receipt=%+v syncs=%d", retry, second.syncCalls)
	}
	for _, attempt := range retry.Attempts {
		if attempt.Disposition != DispositionAbsent {
			t.Fatalf("retry attempt=%+v, want absent", attempt)
		}
	}
}

func TestExecuteAllAbsentStillSyncsAndEmptyRetireIsInert(t *testing.T) {
	device := &scriptedEffects{remove: func(string, int) error { return fmt.Errorf("already gone: %w", fs.ErrNotExist) }}
	receipt, err := Execute(inputWithLogs(3, 7), device)
	if err != nil || receipt.Stage != StageDurable || device.syncCalls != 1 {
		t.Fatalf("all-absent receipt=%+v err=%v syncs=%d", receipt, err, device.syncCalls)
	}

	empty := inputWithLogs(3)
	empty.Prior.LogNumber = 0
	empty.Committed.PrevLogNumber = 3
	nilReceipt, err := Execute(empty, nil)
	if err != nil || nilReceipt.Stage != StageNoEffects || len(nilReceipt.Attempts) != 0 {
		t.Fatalf("empty plan receipt=%+v err=%v", nilReceipt, err)
	}
}

func TestExecuteValidationAndNilDeviceAreInert(t *testing.T) {
	invalid := inputWithLogs(3)
	invalid.MetadataAcknowledged = false
	device := &scriptedEffects{}
	if receipt, err := Execute(invalid, device); !errors.Is(err, storageleveldbwalretirementplan.ErrMetadataNotAcknowledged) || !reflect.DeepEqual(receipt, Receipt{}) {
		t.Fatalf("invalid receipt=%+v error=%v", receipt, err)
	}
	if len(device.removeCalls) != 0 || device.syncCalls != 0 {
		t.Fatalf("invalid input called effects: %+v", device)
	}
	if receipt, err := Execute(inputWithLogs(3), nil); err != ErrNilEffects || !reflect.DeepEqual(receipt, Receipt{}) {
		t.Fatalf("nil effects receipt=%+v error=%v", receipt, err)
	}
	var typedNil *scriptedEffects
	if receipt, err := Execute(inputWithLogs(3), typedNil); err != ErrNilEffects || !reflect.DeepEqual(receipt, Receipt{}) {
		t.Fatalf("typed nil effects receipt=%+v error=%v", receipt, err)
	}
}

type failureModel struct {
	visible       map[string]bool
	durable       map[string]bool
	removeFailure int
	removeAfter   bool
	syncFailure   bool
	syncAfter     bool
	removeCalls   []string
	syncCalls     int
}

func newFailureModel(names ...string) *failureModel {
	model := &failureModel{visible: map[string]bool{}, durable: map[string]bool{}, removeFailure: -1}
	for _, name := range names {
		model.visible[name], model.durable[name] = true, true
	}
	return model
}

func (model *failureModel) RemoveWAL(name string) error {
	index := len(model.removeCalls)
	model.removeCalls = append(model.removeCalls, name)
	if !model.visible[name] {
		return fs.ErrNotExist
	}
	if index == model.removeFailure {
		if model.removeAfter {
			model.visible[name] = false
		}
		return errInjectedRemove
	}
	model.visible[name] = false
	return nil
}

func (model *failureModel) Sync() error {
	model.syncCalls++
	if model.syncFailure {
		if model.syncAfter {
			model.durable = cloneNames(model.visible)
		}
		return errInjectedSync
	}
	model.durable = cloneNames(model.visible)
	return nil
}

func (model *failureModel) powerLoss() {
	model.visible = cloneNames(model.durable)
	model.removeCalls = nil
	model.syncCalls = 0
	model.removeFailure = -1
	model.syncFailure = false
}

var (
	errInjectedRemove = errors.New("modeled removal failure")
	errInjectedSync   = errors.New("modeled directory sync failure")
)

func cloneNames(source map[string]bool) map[string]bool {
	clone := make(map[string]bool, len(source))
	for name, present := range source {
		clone[name] = present
	}
	return clone
}

func TestExecuteRetryAfterEveryRemovalAndSyncPowerLossCut(t *testing.T) {
	input := inputWithLogs(3, 7)
	scenarios := []struct {
		name  string
		setup func(*failureModel)
	}{
		{"first-remove-before-effect", func(m *failureModel) { m.removeFailure = 0 }},
		{"first-remove-after-effect", func(m *failureModel) { m.removeFailure, m.removeAfter = 0, true }},
		{"second-remove-before-effect", func(m *failureModel) { m.removeFailure = 1 }},
		{"second-remove-after-effect", func(m *failureModel) { m.removeFailure, m.removeAfter = 1, true }},
		{"sync-no-durable-effect", func(m *failureModel) { m.syncFailure = true }},
		{"sync-durable-effect-lost-ack", func(m *failureModel) { m.syncFailure, m.syncAfter = true, true }},
	}
	for _, scenario := range scenarios {
		t.Run(scenario.name, func(t *testing.T) {
			model := newFailureModel("000003.log", "000007.log", "000008.log")
			scenario.setup(model)
			_, firstErr := Execute(input, model)
			if firstErr == nil {
				t.Fatal("injected failure was not returned")
			}
			model.powerLoss()
			receipt, err := Execute(input, model)
			if err != nil || receipt.Stage != StageDurable {
				t.Fatalf("retry receipt=%+v error=%v", receipt, err)
			}
			if model.durable["000003.log"] || model.durable["000007.log"] || !model.durable["000008.log"] {
				t.Fatalf("post-retry durable namespace=%v", model.durable)
			}
		})
	}
}

func FuzzExecuteFailureCuts(f *testing.F) {
	f.Add(uint8(4), uint8(0), uint8(0))
	f.Add(uint8(6), uint8(2), uint8(1))
	f.Add(uint8(0), uint8(255), uint8(3))
	f.Fuzz(func(t *testing.T, countRaw, failureRaw, modeRaw uint8) {
		count := int(countRaw % 10)
		numbers := make([]uint64, count)
		for i := range numbers {
			numbers[i] = uint64(i + 1)
		}
		input := inputWithLogs(numbers...)
		model := newFailureModel()
		for _, log := range input.RetirementLogs {
			model.visible[log.Name], model.durable[log.Name] = true, true
		}
		mode := modeRaw % 4
		planned, err := storageleveldbwalretirementplan.Compose(input)
		if err != nil {
			t.Fatalf("generated input refused: %v", err)
		}
		switch mode {
		case 1, 2:
			if len(planned.Retire) > 0 {
				model.removeFailure = int(failureRaw) % len(planned.Retire)
				model.removeAfter = mode == 2
			}
		case 3:
			model.syncFailure = true
			model.syncAfter = failureRaw%2 == 1
		}
		_, firstErr := Execute(input, model)
		if mode == 0 && err != nil {
			t.Fatalf("modeled success failed: %v", err)
		}
		if mode != 0 && firstErr == nil && len(planned.Retire) > 0 {
			t.Fatal("modeled failure was not returned")
		}
		model.powerLoss()
		retry, err := Execute(input, model)
		if err != nil || retry.Stage != expectedStage(len(planned.Retire)) {
			t.Fatalf("retry receipt=%+v err=%v plan=%+v", retry, err, planned)
		}
		for _, log := range planned.Retire {
			if model.durable[log.Name] {
				t.Fatalf("retired name remained durable: %+v", log)
			}
		}
	})
}

func expectedStage(attempts int) Stage {
	if attempts == 0 {
		return StageNoEffects
	}
	return StageDurable
}
