package storagelsmrunintentreplay

import (
	"errors"
	"reflect"
	"testing"

	storagelsmrunownershipmodel "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-ownership-model"
)

func event(phase Phase, kind OperationKind, runID, operationID uint64, outcome Outcome) Event {
	return Event{
		Phase:          phase,
		Kind:           kind,
		NamespaceToken: 41,
		RunID:          runID,
		OperationID:    operationID,
		Outcome:        outcome,
	}
}

func replayLimits(events, operations uint64) Limits {
	return Limits{MaxEvents: events, MaxOperations: operations}
}

func TestReplayPreservesCreateCleanupRetryOrder(t *testing.T) {
	events := []Event{
		event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown),
		event(PhaseResult, OperationCreate, 1, 1, OutcomeCreated),
		event(PhaseIntent, OperationCleanup, 1, 2, OutcomeUnknown),
		event(PhaseResult, OperationCleanup, 1, 2, OutcomeRefused),
		event(PhaseIntent, OperationCleanup, 1, 3, OutcomeUnknown),
		event(PhaseFinalizeUnknown, OperationCleanup, 1, 3, OutcomeUnknown),
		event(PhaseIntent, OperationCleanup, 1, 4, OutcomeUnknown),
		event(PhaseResult, OperationCleanup, 1, 4, OutcomeAcknowledged),
	}
	got, err := Replay(41, events, replayLimits(8, 4))
	if err != nil {
		t.Fatal(err)
	}
	if got.HasPendingTail || got.PendingTail != nil || len(got.Observations) != 4 {
		t.Fatalf("result=%+v, want four closed operations", got)
	}
	wantOutcomes := []Outcome{OutcomeCreated, OutcomeRefused, OutcomeUncertain, OutcomeAcknowledged}
	wantCreate := []storagelsmrunownershipmodel.CreateOutcome{
		storagelsmrunownershipmodel.CreateCreated,
		storagelsmrunownershipmodel.CreateCreated,
		storagelsmrunownershipmodel.CreateCreated,
		storagelsmrunownershipmodel.CreateCreated,
	}
	wantCleanup := []storagelsmrunownershipmodel.CleanupOutcome{
		storagelsmrunownershipmodel.CleanupNotAttempted,
		storagelsmrunownershipmodel.CleanupRefused,
		storagelsmrunownershipmodel.CleanupUncertain,
		storagelsmrunownershipmodel.CleanupAcknowledged,
	}
	for index, observation := range got.Observations {
		if observation.Outcome != wantOutcomes[index] || observation.Operation.OperationID != uint64(index+1) {
			t.Fatalf("observation[%d]=%+v", index, observation)
		}
		if observation.Record.CreateOutcome != wantCreate[index] || observation.Record.CleanupOutcome != wantCleanup[index] {
			t.Fatalf("record[%d]=%+v", index, observation.Record)
		}
	}
}

func TestReplayTailIsConservativeAndExplicitFinalizerAllowsContinuation(t *testing.T) {
	create := event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown)
	result, err := Replay(41, []Event{create}, replayLimits(1, 1))
	if err != nil || !result.HasPendingTail || result.PendingTail == nil || len(result.Observations) != 1 {
		t.Fatalf("tail replay=(%+v,%v)", result, err)
	}
	if result.Observations[0].Outcome != OutcomeUnknown || result.Observations[0].Record.CreateOutcome != storagelsmrunownershipmodel.CreateUnknown {
		t.Fatalf("missing create result was not unresolved: %+v", result.Observations[0])
	}
	if *result.PendingTail != (OperationIdentity{NamespaceToken: 41, RunID: 1, OperationID: 1, Kind: OperationCreate}) {
		t.Fatalf("pending tail=%+v", *result.PendingTail)
	}
	resolved, err := Replay(41, []Event{create, event(PhaseResult, OperationCreate, 1, 1, OutcomeCreated)}, replayLimits(2, 1))
	if err != nil || len(resolved.Observations) != 1 || resolved.Observations[0].Record.CreateOutcome != storagelsmrunownershipmodel.CreateCreated {
		t.Fatalf("fresh complete replay=(%+v,%v)", resolved, err)
	}
	if result.Observations[0].Record.CreateOutcome != storagelsmrunownershipmodel.CreateUnknown {
		t.Fatalf("earlier tail result was mutated: %+v", result.Observations[0])
	}

	transcript := []Event{
		create,
		event(PhaseFinalizeUnknown, OperationCreate, 1, 1, OutcomeUnknown),
		event(PhaseIntent, OperationCreate, 2, 2, OutcomeUnknown),
		event(PhaseResult, OperationCreate, 2, 2, OutcomeCreated),
	}
	closed, err := Replay(41, transcript, replayLimits(4, 2))
	if err != nil || closed.HasPendingTail || len(closed.Observations) != 2 {
		t.Fatalf("finalized continuation=(%+v,%v)", closed, err)
	}
	if closed.Observations[0].Outcome != OutcomeUnknown || closed.Observations[1].Outcome != OutcomeCreated {
		t.Fatalf("continuation observations=%+v", closed.Observations)
	}

	late := append([]Event(nil), transcript[:2]...)
	late = append(late, event(PhaseIntent, OperationCreate, 2, 2, OutcomeUnknown), event(PhaseResult, OperationCreate, 1, 1, OutcomeCreated))
	if got, err := Replay(41, late, replayLimits(4, 2)); !errors.Is(err, ErrStaleOperation) || !reflect.DeepEqual(got, ReplayResult{}) {
		t.Fatalf("late result after finalize=(%+v,%v)", got, err)
	}
}

func TestCleanupTailFinalizationKeepsRunRetryable(t *testing.T) {
	events := []Event{
		event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown),
		event(PhaseResult, OperationCreate, 1, 1, OutcomeCreated),
		event(PhaseIntent, OperationCleanup, 1, 2, OutcomeUnknown),
		event(PhaseFinalizeUnknown, OperationCleanup, 1, 2, OutcomeUnknown),
		event(PhaseIntent, OperationCleanup, 1, 3, OutcomeUnknown),
		event(PhaseResult, OperationCleanup, 1, 3, OutcomeAcknowledged),
	}
	got, err := Replay(41, events, replayLimits(6, 3))
	if err != nil || got.HasPendingTail || len(got.Observations) != 3 {
		t.Fatalf("cleanup continuation=(%+v,%v)", got, err)
	}
	if got.Observations[1].Outcome != OutcomeUncertain || got.Observations[1].Record.CleanupOutcome != storagelsmrunownershipmodel.CleanupUncertain {
		t.Fatalf("cleanup finalization=%+v", got.Observations[1])
	}
	if got.Observations[2].Outcome != OutcomeAcknowledged || got.Observations[2].Record.CleanupOutcome != storagelsmrunownershipmodel.CleanupAcknowledged {
		t.Fatalf("cleanup retry=%+v", got.Observations[2])
	}

	stale := append([]Event(nil), events[:4]...)
	stale = append(stale, event(PhaseIntent, OperationCleanup, 1, 3, OutcomeUnknown), event(PhaseResult, OperationCleanup, 1, 2, OutcomeAcknowledged))
	if got, err := Replay(41, stale, replayLimits(6, 3)); !errors.Is(err, ErrStaleOperation) || !reflect.DeepEqual(got, ReplayResult{}) {
		t.Fatalf("stale cleanup ack after retry intent=(%+v,%v)", got, err)
	}
}

func TestReplayMissingNoEffectAndUnknownCreateResults(t *testing.T) {
	events := []Event{
		event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown),
		event(PhaseResult, OperationCreate, 1, 1, OutcomeNoEffect),
		event(PhaseIntent, OperationCreate, 2, 2, OutcomeUnknown),
		event(PhaseResult, OperationCreate, 2, 2, Outcome(255)),
	}
	got, err := Replay(41, events, replayLimits(4, 2))
	if err != nil || len(got.Observations) != 2 {
		t.Fatalf("Replay=(%+v,%v)", got, err)
	}
	if got.Observations[0].Record.CreateOutcome != storagelsmrunownershipmodel.CreateNoEffect || got.Observations[1].Record.CreateOutcome != storagelsmrunownershipmodel.CreateUnknown {
		t.Fatalf("outcomes=%+v", got.Observations)
	}
}

func TestMissingCleanupResultIsUncertainAndRetryable(t *testing.T) {
	events := []Event{
		event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown),
		event(PhaseResult, OperationCreate, 1, 1, OutcomeCreated),
		event(PhaseIntent, OperationCleanup, 1, 2, OutcomeUnknown),
	}
	got, err := Replay(41, events, replayLimits(3, 2))
	if err != nil || !got.HasPendingTail || got.PendingTail == nil || len(got.Observations) != 2 {
		t.Fatalf("cleanup tail=(%+v,%v)", got, err)
	}
	last := got.Observations[1]
	if last.Outcome != OutcomeUncertain || last.Record.CleanupOutcome != storagelsmrunownershipmodel.CleanupUncertain {
		t.Fatalf("missing cleanup result classified as %+v", last)
	}
}

func TestReplayRefusesMalformedHistoriesAtomically(t *testing.T) {
	validPrefix := []Event{
		event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown),
		event(PhaseResult, OperationCreate, 1, 1, OutcomeCreated),
	}
	tests := []struct {
		name   string
		events []Event
		limits Limits
		want   error
	}{
		{"result without intent", []Event{event(PhaseResult, OperationCreate, 1, 1, OutcomeCreated)}, replayLimits(1, 1), ErrNoPendingIntent},
		{"operation gap", []Event{event(PhaseIntent, OperationCreate, 1, 2, OutcomeUnknown)}, replayLimits(1, 1), ErrOperationGap},
		{"run gap", []Event{event(PhaseIntent, OperationCreate, 2, 1, OutcomeUnknown)}, replayLimits(1, 1), ErrRunIDGap},
		{"overlapping intent", []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown), event(PhaseIntent, OperationCreate, 2, 2, OutcomeUnknown)}, replayLimits(2, 2), ErrIntentPending},
		{"wrong result tuple", []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown), event(PhaseResult, OperationCreate, 2, 1, OutcomeCreated)}, replayLimits(2, 1), ErrStaleOperation},
		{"foreign namespace", []Event{{Phase: PhaseIntent, Kind: OperationCreate, NamespaceToken: 9, RunID: 1, OperationID: 1}}, replayLimits(1, 1), storagelsmrunownershipmodel.ErrWrongNamespace},
		{"zero run ID", []Event{event(PhaseIntent, OperationCreate, 0, 1, OutcomeUnknown)}, replayLimits(1, 1), ErrInvalidIdentity},
		{"intent with outcome", []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeCreated)}, replayLimits(1, 1), ErrInvalidEvent},
		{"positive finalizer outcome", []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown), event(PhaseFinalizeUnknown, OperationCreate, 1, 1, OutcomeCreated)}, replayLimits(2, 1), ErrInvalidEvent},
		{"finalizer without intent", []Event{event(PhaseFinalizeUnknown, OperationCreate, 1, 1, OutcomeUnknown)}, replayLimits(1, 1), ErrNoPendingIntent},
		{"mismatched finalizer", []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown), event(PhaseFinalizeUnknown, OperationCreate, 2, 1, OutcomeUnknown)}, replayLimits(2, 1), ErrStaleOperation},
		{"bad phase", []Event{{Phase: Phase(99), Kind: OperationCreate, NamespaceToken: 41, RunID: 1, OperationID: 1}}, replayLimits(1, 1), ErrInvalidEvent},
		{"bad kind", []Event{{Phase: PhaseIntent, Kind: OperationKind(99), NamespaceToken: 41, RunID: 1, OperationID: 1}}, replayLimits(1, 1), ErrInvalidEvent},
		{"event cap", validPrefix, replayLimits(1, 1), ErrEventLimit},
		{"operation cap", validPrefix, replayLimits(2, 0), ErrOperationLimit},
		{"cleanup unknown", []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown), event(PhaseResult, OperationCreate, 1, 1, OutcomeUnknown), event(PhaseIntent, OperationCleanup, 1, 2, OutcomeUnknown)}, replayLimits(3, 2), ErrRunNotCreated},
		{"cleanup no effect", []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown), event(PhaseResult, OperationCreate, 1, 1, OutcomeNoEffect), event(PhaseIntent, OperationCleanup, 1, 2, OutcomeUnknown)}, replayLimits(3, 2), ErrRunNotCreated},
		{"cleanup acknowledged twice", []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown), event(PhaseResult, OperationCreate, 1, 1, OutcomeCreated), event(PhaseIntent, OperationCleanup, 1, 2, OutcomeUnknown), event(PhaseResult, OperationCleanup, 1, 2, OutcomeAcknowledged), event(PhaseIntent, OperationCleanup, 1, 3, OutcomeUnknown)}, replayLimits(5, 3), ErrRunAlreadyClean},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			got, err := Replay(41, test.events, test.limits)
			if !errors.Is(err, test.want) || !reflect.DeepEqual(got, ReplayResult{}) {
				t.Fatalf("Replay=(%+v,%v), want zero result and %v", got, err, test.want)
			}
		})
	}
	if got, err := Replay(0, nil, Limits{}); !errors.Is(err, ErrInvalidNamespace) || !reflect.DeepEqual(got, ReplayResult{}) {
		t.Fatalf("zero namespace=(%+v,%v)", got, err)
	}
}

func TestOutcomeNormalizationAndClassifierInvariantErrors(t *testing.T) {
	if got := normalizeOutcome(OperationCreate, OutcomeUncertain); got != OutcomeUnknown {
		t.Fatalf("create uncertain normalized to %v", got)
	}
	if got := normalizeOutcome(OperationCleanup, OutcomeNoEffect); got != OutcomeUncertain {
		t.Fatalf("cleanup no-effect normalized to %v", got)
	}
	model, err := storagelsmrunownershipmodel.New(41, storagelsmrunownershipmodel.Limits{MaxRecords: 1})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := classify(model, OperationIdentity{NamespaceToken: 41, RunID: 2, OperationID: 1, Kind: OperationCreate}, OutcomeCreated); !errors.Is(err, storagelsmrunownershipmodel.ErrRunIDGap) {
		t.Fatalf("create invariant error=%v", err)
	}
	if _, err := classify(model, OperationIdentity{NamespaceToken: 41, RunID: 1, OperationID: 1, Kind: OperationCleanup}, OutcomeAcknowledged); !errors.Is(err, storagelsmrunownershipmodel.ErrUnknownRunID) {
		t.Fatalf("cleanup invariant error=%v", err)
	}
}

func TestReplayZeroCapsAndDetachedResults(t *testing.T) {
	if got, err := Replay(41, nil, Limits{}); err != nil || len(got.Observations) != 0 || got.HasPendingTail {
		t.Fatalf("zero-cap empty replay=(%+v,%v)", got, err)
	}
	if got, err := Replay(41, []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown)}, replayLimits(1, 1)); err != nil {
		t.Fatal(err)
	} else {
		*got.PendingTail = OperationIdentity{}
		got.Observations[0].Record.CreateOutcome = storagelsmrunownershipmodel.CreateCreated
	}
	clean, err := Replay(41, []Event{event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown)}, replayLimits(1, 1))
	if err != nil || !clean.HasPendingTail || clean.PendingTail.RunID != 1 || clean.Observations[0].Record.CreateOutcome != storagelsmrunownershipmodel.CreateUnknown {
		t.Fatalf("detached replay=(%+v,%v)", clean, err)
	}
}

func TestReplayEveryCrashPrefixAgainstOracle(t *testing.T) {
	transcript := []Event{
		event(PhaseIntent, OperationCreate, 1, 1, OutcomeUnknown),
		event(PhaseResult, OperationCreate, 1, 1, OutcomeCreated),
		event(PhaseIntent, OperationCleanup, 1, 2, OutcomeUnknown),
		event(PhaseFinalizeUnknown, OperationCleanup, 1, 2, OutcomeUnknown),
		event(PhaseIntent, OperationCleanup, 1, 3, OutcomeUnknown),
		event(PhaseResult, OperationCleanup, 1, 3, OutcomeAcknowledged),
		event(PhaseIntent, OperationCreate, 2, 4, OutcomeUnknown),
		event(PhaseResult, OperationCreate, 2, 4, OutcomeNoEffect),
	}
	for end := range len(transcript) + 1 {
		prefix := transcript[:end]
		want, wantErr := oracleReplay(41, prefix, replayLimits(uint64(len(prefix)), 8))
		got, gotErr := Replay(41, prefix, replayLimits(uint64(len(prefix)), 8))
		if (wantErr == nil) != (gotErr == nil) || !reflect.DeepEqual(got, want) {
			t.Fatalf("prefix %d: Replay=(%+v,%v), oracle=(%+v,%v)", end, got, gotErr, want, wantErr)
		}
	}
}

func FuzzReplayMatchesBoundedOracle(f *testing.F) {
	for _, seed := range [][]byte{
		{}, {1}, {1, 2}, {1, 2, 3, 4}, {0xff, 0, 1, 2, 3}, {1, 1, 2, 2, 3, 3},
	} {
		f.Add(seed, uint8(4))
	}
	f.Fuzz(func(t *testing.T, encoded []byte, operationCap uint8) {
		if len(encoded) > 80 {
			encoded = encoded[:80]
		}
		events := make([]Event, len(encoded))
		for index, value := range encoded {
			runID := uint64(value&3) + 1
			operationID := uint64(value>>2&3) + 1
			phase := Phase(value%4 + 1)
			kind := OperationKind((value>>3)%3 + 1)
			outcome := Outcome(value >> 5)
			events[index] = event(phase, kind, runID, operationID, outcome)
		}
		limits := replayLimits(uint64(len(events)), uint64(operationCap%12))
		want, wantErr := oracleReplay(41, events, limits)
		got, gotErr := Replay(41, events, limits)
		if (wantErr == nil) != (gotErr == nil) || !reflect.DeepEqual(got, want) {
			t.Fatalf("Replay=(%+v,%v), oracle=(%+v,%v), events=%+v", got, gotErr, want, wantErr, events)
		}
	})
}

// oracleReplay is a deliberately separate small transition implementation. It
// uses plain maps and explicit phase checks rather than production helpers.
func oracleReplay(namespace uint64, events []Event, limits Limits) (ReplayResult, error) {
	if namespace == 0 || uint64(len(events)) > limits.MaxEvents {
		return ReplayResult{}, errors.New("oracle admission refusal")
	}
	intents := uint64(0)
	for _, item := range events {
		if item.Phase == PhaseIntent {
			intents++
		}
	}
	if intents > limits.MaxOperations {
		return ReplayResult{}, errors.New("oracle operation refusal")
	}
	records := make(map[uint64]storagelsmrunownershipmodel.Record, int(intents))
	var waiting *OperationIdentity
	var runHigh uint64
	var operationHigh uint64
	result := ReplayResult{Observations: make([]Observation, 0, int(intents))}

	for _, item := range events {
		id := OperationIdentity{NamespaceToken: item.NamespaceToken, RunID: item.RunID, OperationID: item.OperationID, Kind: item.Kind}
		if id.NamespaceToken != namespace || id.NamespaceToken == 0 || id.RunID == 0 || id.OperationID == 0 || (id.Kind != OperationCreate && id.Kind != OperationCleanup) {
			return ReplayResult{}, errors.New("oracle identity refusal")
		}
		switch item.Phase {
		case PhaseIntent:
			if item.Outcome != OutcomeUnknown || waiting != nil || operationHigh == ^uint64(0) || id.OperationID != operationHigh+1 {
				return ReplayResult{}, errors.New("oracle intent refusal")
			}
			if id.Kind == OperationCreate {
				if runHigh == ^uint64(0) || id.RunID != runHigh+1 {
					return ReplayResult{}, errors.New("oracle run sequence refusal")
				}
				runHigh = id.RunID
			} else {
				record, ok := records[id.RunID]
				if !ok || record.CreateOutcome != storagelsmrunownershipmodel.CreateCreated || record.CleanupOutcome == storagelsmrunownershipmodel.CleanupAcknowledged {
					return ReplayResult{}, errors.New("oracle cleanup target refusal")
				}
			}
			copyID := id
			waiting = &copyID
			operationHigh = id.OperationID

		case PhaseResult, PhaseFinalizeUnknown:
			if waiting == nil || *waiting != id {
				return ReplayResult{}, errors.New("oracle pending identity refusal")
			}
			outcome := item.Outcome
			if item.Phase == PhaseFinalizeUnknown {
				if item.Outcome != OutcomeUnknown {
					return ReplayResult{}, errors.New("oracle finalizer shape refusal")
				}
				outcome = OutcomeUnknown
				if id.Kind == OperationCleanup {
					outcome = OutcomeUncertain
				}
			} else if id.Kind == OperationCreate {
				if outcome != OutcomeCreated && outcome != OutcomeNoEffect {
					outcome = OutcomeUnknown
				}
			} else if outcome != OutcomeAcknowledged && outcome != OutcomeRefused {
				outcome = OutcomeUncertain
			}
			var record storagelsmrunownershipmodel.Record
			if id.Kind == OperationCreate {
				createOutcome := storagelsmrunownershipmodel.CreateUnknown
				if outcome == OutcomeCreated {
					createOutcome = storagelsmrunownershipmodel.CreateCreated
				} else if outcome == OutcomeNoEffect {
					createOutcome = storagelsmrunownershipmodel.CreateNoEffect
				}
				record = storagelsmrunownershipmodel.Record{Identity: storagelsmrunownershipmodel.RunIdentity{NamespaceToken: namespace, RunID: id.RunID}, CreateOutcome: createOutcome, CleanupOutcome: storagelsmrunownershipmodel.CleanupNotAttempted}
			} else {
				record = records[id.RunID]
				record.CleanupOutcome = storagelsmrunownershipmodel.CleanupUncertain
				if outcome == OutcomeAcknowledged {
					record.CleanupOutcome = storagelsmrunownershipmodel.CleanupAcknowledged
				} else if outcome == OutcomeRefused {
					record.CleanupOutcome = storagelsmrunownershipmodel.CleanupRefused
				}
			}
			records[id.RunID] = record
			result.Observations = append(result.Observations, Observation{Operation: id, Outcome: outcome, Record: record})
			waiting = nil

		default:
			return ReplayResult{}, errors.New("oracle phase refusal")
		}
	}
	if waiting != nil {
		outcome := OutcomeUnknown
		if waiting.Kind == OperationCleanup {
			outcome = OutcomeUncertain
		}
		var record storagelsmrunownershipmodel.Record
		if waiting.Kind == OperationCreate {
			record = storagelsmrunownershipmodel.Record{Identity: storagelsmrunownershipmodel.RunIdentity{NamespaceToken: namespace, RunID: waiting.RunID}, CreateOutcome: storagelsmrunownershipmodel.CreateUnknown, CleanupOutcome: storagelsmrunownershipmodel.CleanupNotAttempted}
		} else {
			record = records[waiting.RunID]
			record.CleanupOutcome = storagelsmrunownershipmodel.CleanupUncertain
		}
		result.Observations = append(result.Observations, Observation{Operation: *waiting, Outcome: outcome, Record: record})
		copyID := *waiting
		result.PendingTail = &copyID
		result.HasPendingTail = true
	}
	return result, nil
}
