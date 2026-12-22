package storagelsmrunownershipmodel

import (
	"reflect"
	"testing"
)

func newModel(t *testing.T, namespace uint64, max int) *Model {
	t.Helper()
	model, err := New(namespace, Limits{MaxRecords: max})
	if err != nil {
		t.Fatal(err)
	}
	return model
}

func identity(namespace, id uint64) RunIdentity {
	return RunIdentity{NamespaceToken: namespace, RunID: id}
}

func TestConstructorNilValuesAndZeroRecordCap(t *testing.T) {
	if _, err := New(0, Limits{MaxRecords: 1}); err != ErrInvalidNamespace {
		t.Fatalf("New zero namespace=%v", err)
	}
	if _, err := New(1, Limits{MaxRecords: -1}); err != ErrInvalidLimits {
		t.Fatalf("New negative cap=%v", err)
	}
	model := newModel(t, 9, 0)
	if model.NamespaceToken() != 9 || model.RecordCount() != 0 || model.HighWatermark() != 0 || model.Snapshot() != nil {
		t.Fatal("new empty model has unexpected state")
	}
	if _, err := model.ObserveCreate(identity(9, 1), CreateCreated); err != ErrRecordCapacity {
		t.Fatalf("zero-cap create=%v", err)
	}
	if model.HighWatermark() != 0 || model.RecordCount() != 0 {
		t.Fatal("capacity refusal changed model")
	}
	var nilModel *Model
	if _, err := nilModel.ObserveCreate(identity(9, 1), CreateCreated); err != ErrNilModel {
		t.Fatalf("nil create=%v", err)
	}
	if _, err := nilModel.ObserveCleanup(identity(9, 1), CleanupAcknowledged); err != ErrNilModel {
		t.Fatalf("nil cleanup=%v", err)
	}
	if record, ok := nilModel.Lookup(identity(9, 1)); ok || record != (Record{}) || nilModel.Snapshot() != nil || nilModel.NamespaceToken() != 0 || nilModel.HighWatermark() != 0 || nilModel.RecordCount() != 0 {
		t.Fatalf("nil accessors record=%+v ok=%v", record, ok)
	}
	var zeroModel Model
	if _, err := zeroModel.ObserveCreate(identity(9, 1), CreateCreated); err != ErrNilModel {
		t.Fatalf("zero-value create=%v", err)
	}
	if _, err := zeroModel.ObserveCleanup(identity(9, 1), CleanupAcknowledged); err != ErrNilModel {
		t.Fatalf("zero-value cleanup=%v", err)
	}
}

func TestCreateOutcomesConsumeContiguousIDsAndRefusalsAreAtomic(t *testing.T) {
	model := newModel(t, 7, 3)
	created, err := model.ObserveCreate(identity(7, 1), CreateCreated)
	if err != nil || created.CreateOutcome != CreateCreated || created.CleanupOutcome != CleanupNotAttempted {
		t.Fatalf("create 1=(%+v,%v)", created, err)
	}
	before := model.Snapshot()
	if _, err := model.ObserveCreate(identity(7, 3), CreateNoEffect); err != ErrRunIDGap {
		t.Fatalf("create gap=%v", err)
	}
	if !reflect.DeepEqual(model.Snapshot(), before) || model.HighWatermark() != 1 {
		t.Fatal("gap refusal changed model")
	}
	unknown, err := model.ObserveCreate(identity(7, 2), CreateOutcome(255))
	if err != nil || unknown.CreateOutcome != CreateUnknown {
		t.Fatalf("invalid create outcome=(%+v,%v)", unknown, err)
	}
	noEffect, err := model.ObserveCreate(identity(7, 3), CreateNoEffect)
	if err != nil || noEffect.CreateOutcome != CreateNoEffect || model.HighWatermark() != 3 {
		t.Fatalf("no-effect create=(%+v,%v) high=%d", noEffect, err, model.HighWatermark())
	}
	if _, err := model.ObserveCreate(identity(7, 2), CreateCreated); err != ErrDuplicateRunID {
		t.Fatalf("reused ID=%v", err)
	}
	if _, err := model.ObserveCreate(identity(7, 4), CreateCreated); err != ErrRecordCapacity {
		t.Fatalf("full model=%v", err)
	}
	if !reflect.DeepEqual(model.Snapshot(), []Record{created, unknown, noEffect}) || model.HighWatermark() != 3 {
		t.Fatalf("refusals changed state: %+v high=%d", model.Snapshot(), model.HighWatermark())
	}
}

func TestIdentityValidationAndWrongNamespaceDoNotChangeState(t *testing.T) {
	model := newModel(t, 11, 2)
	if _, err := model.ObserveCreate(RunIdentity{RunID: 1}, CreateCreated); err != ErrInvalidNamespace {
		t.Fatalf("zero namespace=%v", err)
	}
	if _, err := model.ObserveCreate(identity(11, 0), CreateCreated); err != ErrInvalidRunID {
		t.Fatalf("zero run ID=%v", err)
	}
	if _, err := model.ObserveCreate(identity(12, 1), CreateCreated); err != ErrWrongNamespace {
		t.Fatalf("foreign create=%v", err)
	}
	if _, err := model.ObserveCleanup(identity(12, 1), CleanupAcknowledged); err != ErrWrongNamespace {
		t.Fatalf("foreign cleanup=%v", err)
	}
	if _, err := model.ObserveCreate(identity(11, 1), CreateCreated); err != nil {
		t.Fatal(err)
	}
	if _, err := model.ObserveCleanup(RunIdentity{RunID: 1}, CleanupAcknowledged); err != ErrInvalidNamespace {
		t.Fatalf("cleanup zero namespace=%v", err)
	}
	if _, err := model.ObserveCleanup(identity(11, 0), CleanupAcknowledged); err != ErrInvalidRunID {
		t.Fatalf("cleanup zero ID=%v", err)
	}
	if !reflect.DeepEqual(model.Snapshot(), []Record{{Identity: identity(11, 1), CreateOutcome: CreateCreated, CleanupOutcome: CleanupNotAttempted}}) {
		t.Fatalf("validation refusal changed state: %+v", model.Snapshot())
	}
}

func TestNoEffectAndUnknownNeverAcceptCleanup(t *testing.T) {
	model := newModel(t, 3, 2)
	if _, err := model.ObserveCreate(identity(3, 1), CreateNoEffect); err != nil {
		t.Fatal(err)
	}
	if _, err := model.ObserveCreate(identity(3, 2), CreateUnknown); err != nil {
		t.Fatal(err)
	}
	before := model.Snapshot()
	for _, id := range []uint64{1, 2} {
		if _, err := model.ObserveCleanup(identity(3, id), CleanupAcknowledged); err != ErrCleanupNotOwned {
			t.Fatalf("cleanup non-created %d=%v", id, err)
		}
	}
	if !reflect.DeepEqual(model.Snapshot(), before) {
		t.Fatalf("non-owned cleanup changed state: %+v", model.Snapshot())
	}
}

func TestCleanupRefusalUncertaintyAcknowledgmentAndStaleRefusal(t *testing.T) {
	model := newModel(t, 5, 2)
	created, err := model.ObserveCreate(identity(5, 1), CreateCreated)
	if err != nil {
		t.Fatal(err)
	}
	refused, err := model.ObserveCleanup(identity(5, 1), CleanupRefused)
	if err != nil || refused.CleanupOutcome != CleanupRefused {
		t.Fatalf("refused cleanup=(%+v,%v)", refused, err)
	}
	uncertain, err := model.ObserveCleanup(identity(5, 1), CleanupOutcome(255))
	if err != nil || uncertain.CleanupOutcome != CleanupUncertain {
		t.Fatalf("uncertain cleanup=(%+v,%v)", uncertain, err)
	}
	acknowledged, err := model.ObserveCleanup(identity(5, 1), CleanupAcknowledged)
	if err != nil || acknowledged.CleanupOutcome != CleanupAcknowledged {
		t.Fatalf("acknowledged cleanup=(%+v,%v)", acknowledged, err)
	}
	before := model.Snapshot()
	for _, outcome := range []CleanupOutcome{CleanupAcknowledged, CleanupRefused, CleanupUncertain} {
		if _, err := model.ObserveCleanup(identity(5, 1), outcome); err != ErrCleanupAcknowledged {
			t.Fatalf("stale cleanup outcome %d=%v", outcome, err)
		}
	}
	if _, err := model.ObserveCreate(identity(5, 1), CreateCreated); err != ErrDuplicateRunID {
		t.Fatalf("stale create after ack=%v", err)
	}
	if !reflect.DeepEqual(model.Snapshot(), before) || created.CleanupOutcome != CleanupNotAttempted {
		t.Fatalf("stale evidence changed tombstone: %+v", model.Snapshot())
	}
}

func TestCleanupUnknownAndRepeatedRefusalAreExplicit(t *testing.T) {
	model := newModel(t, 4, 1)
	if _, err := model.ObserveCleanup(identity(4, 1), CleanupRefused); err != ErrUnknownRunID {
		t.Fatalf("missing identity cleanup=%v", err)
	}
	if _, err := model.ObserveCreate(identity(4, 1), CreateCreated); err != nil {
		t.Fatal(err)
	}
	for attempt := 0; attempt < 2; attempt++ {
		record, err := model.ObserveCleanup(identity(4, 1), CleanupRefused)
		if err != nil || record.CleanupOutcome != CleanupRefused {
			t.Fatalf("refusal retry %d=(%+v,%v)", attempt, record, err)
		}
	}
	if record, ok := model.Lookup(identity(4, 1)); !ok || record.CreateOutcome != CreateCreated || record.CleanupOutcome != CleanupRefused {
		t.Fatalf("pending record=(%+v,%v)", record, ok)
	}
}

func TestNamespaceTokensSeparateSameNumericIDAndRejectStaleAck(t *testing.T) {
	old := newModel(t, 21, 1)
	oldCreated, err := old.ObserveCreate(identity(21, 1), CreateCreated)
	if err != nil {
		t.Fatal(err)
	}
	oldAck, err := old.ObserveCleanup(oldCreated.Identity, CleanupAcknowledged)
	if err != nil {
		t.Fatal(err)
	}
	current := newModel(t, 22, 1)
	newCreated, err := current.ObserveCreate(identity(22, 1), CreateCreated)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := current.ObserveCleanup(oldAck.Identity, CleanupAcknowledged); err != ErrWrongNamespace {
		t.Fatalf("old-lifetime ack=%v", err)
	}
	if record, ok := current.Lookup(newCreated.Identity); !ok || record.CleanupOutcome != CleanupNotAttempted {
		t.Fatalf("stale ack changed new lifetime: %+v %v", record, ok)
	}
}

func TestModelValueCopiesShareCursorAndTombstones(t *testing.T) {
	model := newModel(t, 23, 2)
	copied := *model
	created, err := model.ObserveCreate(identity(23, 1), CreateCreated)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := model.ObserveCleanup(created.Identity, CleanupAcknowledged); err != nil {
		t.Fatal(err)
	}
	if copied.HighWatermark() != 1 {
		t.Fatalf("value copy retained stale high-water mark %d", copied.HighWatermark())
	}
	if _, err := copied.ObserveCreate(identity(23, 1), CreateCreated); err != ErrDuplicateRunID {
		t.Fatalf("copied model reused acknowledged ID: %v", err)
	}
	if record, ok := copied.Lookup(identity(23, 1)); !ok || record.CleanupOutcome != CleanupAcknowledged {
		t.Fatalf("copied model lost cleanup tombstone: %+v, %v", record, ok)
	}
	if !reflect.DeepEqual(model.Snapshot(), copied.Snapshot()) {
		t.Fatalf("value copies diverged: original=%+v copied=%+v", model.Snapshot(), copied.Snapshot())
	}
}

func TestSnapshotIsSortedDetachedAndRetainsTombstones(t *testing.T) {
	model := newModel(t, 13, 3)
	for id, outcome := range []CreateOutcome{CreateUnknown, CreateNoEffect, CreateCreated} {
		if _, err := model.ObserveCreate(identity(13, uint64(id+1)), outcome); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := model.ObserveCleanup(identity(13, 3), CleanupAcknowledged); err != nil {
		t.Fatal(err)
	}
	snapshot := model.Snapshot()
	if len(snapshot) != 3 || snapshot[0].Identity.RunID != 1 || snapshot[1].Identity.RunID != 2 || snapshot[2].Identity.RunID != 3 {
		t.Fatalf("snapshot order=%+v", snapshot)
	}
	snapshot[0] = Record{Identity: identity(99, 99), CreateOutcome: CreateCreated}
	if record, ok := model.Lookup(identity(13, 1)); !ok || record.CreateOutcome != CreateUnknown {
		t.Fatalf("snapshot mutation reached model: %+v %v", record, ok)
	}
	if _, err := model.ObserveCreate(identity(13, 4), CreateCreated); err != ErrRecordCapacity {
		t.Fatalf("tombstone eviction allowed reuse=%v", err)
	}
}

func TestExhaustiveThreeIDHistoriesAgainstIndependentOracle(t *testing.T) {
	for createCode := 0; createCode < 27; createCode++ {
		for cleanupCode := 0; cleanupCode < 64; cleanupCode++ {
			model := newModel(t, 17, 3)
			oracle := make([]Record, 3)
			creates, cleanups := createCode, cleanupCode
			for index := range oracle {
				outcome := CreateOutcome(creates % 3)
				creates /= 3
				id := uint64(index + 1)
				record, err := model.ObserveCreate(identity(17, id), outcome)
				if err != nil {
					t.Fatalf("create case %d/%d ID %d: %v", createCode, cleanupCode, id, err)
				}
				oracle[index] = Record{Identity: identity(17, id), CreateOutcome: outcome, CleanupOutcome: CleanupNotAttempted}
				if record != oracle[index] {
					t.Fatalf("create record=%+v oracle=%+v", record, oracle[index])
				}
			}
			for index := range oracle {
				action := cleanups % 4
				cleanups /= 4
				if action == 0 {
					continue
				}
				if oracle[index].CreateOutcome != CreateCreated {
					if _, err := model.ObserveCleanup(oracle[index].Identity, CleanupAcknowledged); err != ErrCleanupNotOwned {
						t.Fatalf("non-created cleanup case %d/%d: %v", createCode, cleanupCode, err)
					}
					continue
				}
				var outcome CleanupOutcome
				switch action {
				case 1:
					outcome = CleanupRefused
				case 2:
					outcome = CleanupUncertain
				case 3:
					outcome = CleanupAcknowledged
				}
				record, err := model.ObserveCleanup(oracle[index].Identity, outcome)
				if err != nil {
					t.Fatalf("created cleanup case %d/%d: %v", createCode, cleanupCode, err)
				}
				oracle[index].CleanupOutcome = outcome
				if record != oracle[index] {
					t.Fatalf("cleanup record=%+v oracle=%+v", record, oracle[index])
				}
			}
			if !reflect.DeepEqual(model.Snapshot(), oracle) {
				t.Fatalf("history %d/%d snapshot=%+v oracle=%+v", createCode, cleanupCode, model.Snapshot(), oracle)
			}
		}
	}
}

func FuzzOwnershipEvidenceTransitions(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 4, 5, 6, 7})
	f.Add([]byte{0xff, 0, 0x80, 0x31, 0x42})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 64 {
			data = data[:64]
		}
		model := newModel(t, 31, 8)
		for _, value := range data {
			before := model.Snapshot()
			beforeHigh := model.HighWatermark()
			id := uint64(value>>2)%10 + 1
			var err error
			if value&1 == 0 {
				outcome := CreateOutcome((value >> 1) % 5)
				if value&0x80 != 0 {
					id = model.HighWatermark() + 1
				}
				_, err = model.ObserveCreate(identity(31, id), outcome)
			} else {
				outcome := CleanupOutcome((value >> 1) % 6)
				_, err = model.ObserveCleanup(identity(31, id), outcome)
			}
			if err != nil && (!reflect.DeepEqual(model.Snapshot(), before) || model.HighWatermark() != beforeHigh) {
				t.Fatalf("refusal changed model: err=%v before=%+v after=%+v high=%d/%d", err, before, model.Snapshot(), beforeHigh, model.HighWatermark())
			}
			snapshot := model.Snapshot()
			if len(snapshot) > 8 || len(snapshot) != model.RecordCount() {
				t.Fatalf("snapshot bound mismatch length=%d records=%d", len(snapshot), model.RecordCount())
			}
			for index, record := range snapshot {
				if record.Identity.NamespaceToken != 31 || record.Identity.RunID == 0 || record.Identity.RunID > model.HighWatermark() {
					t.Fatalf("invalid retained record %+v high=%d", record, model.HighWatermark())
				}
				if index != 0 && snapshot[index-1].Identity.RunID >= record.Identity.RunID {
					t.Fatalf("snapshot not strictly sorted: %+v", snapshot)
				}
				if record.CreateOutcome != CreateCreated && record.CleanupOutcome != CleanupNotAttempted {
					t.Fatalf("non-created identity has cleanup state %+v", record)
				}
			}
		}
	})
}
