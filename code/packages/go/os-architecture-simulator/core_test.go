package ossimulator

import (
	"bytes"
	"encoding/json"
	"errors"
	"math"
	"strings"
	"testing"
)

func TestStepBudgetsAndSyntheticClock(t *testing.T) {
	machine, err := NewMachine(BatchMonitorProfile{})
	if err != nil {
		t.Fatal(err)
	}
	if events, err := machine.Run(0); err != nil || len(events) != 0 || machine.Tick() != 0 {
		t.Fatalf("zero run: events=%v tick=%d err=%v", events, machine.Tick(), err)
	}
	if _, err := machine.Run(-1); err == nil {
		t.Fatal("negative budget accepted")
	}
	if _, err := machine.Run(MaxRunBudget + 1); err == nil {
		t.Fatal("oversized budget accepted")
	}
	if events, err := machine.Step(); err != nil || len(events) != 0 || machine.Tick() != 1 {
		t.Fatalf("idle step: events=%v tick=%d err=%v", events, machine.Tick(), err)
	}
}

func TestProfileErrorsAndPublicReplayValidation(t *testing.T) {
	if _, err := NewMachine(nil); err == nil {
		t.Fatal("nil profile accepted")
	}
	machine, err := NewMachine(errorProfile{})
	if err != nil {
		t.Fatal(err)
	}
	before, _ := machine.Serialize()
	if _, err := machine.Run(1); err == nil {
		t.Fatal("profile error swallowed")
	}
	after, _ := machine.Serialize()
	if !bytes.Equal(before, after) {
		t.Fatal("profile error committed a transition")
	}
	if _, err := Replay(BatchMonitorProfile{}, []Stimulus{{Kind: "", Data: map[string]any{}}}); err == nil {
		t.Fatal("invalid replay input accepted")
	}
	if machine.ProfileID() != "profile-error-test" {
		t.Fatalf("profile ID = %q", machine.ProfileID())
	}
}

type mutableIDProfile struct {
	id           string
	initialCalls int
}

func (p *mutableIDProfile) ID() string { return p.id }
func (p *mutableIDProfile) InitialState() any {
	p.initialCalls++
	return map[string]any{"count": 0}
}
func (*mutableIDProfile) Transition(state any, _ uint64, _ Stimulus) (any, []Effect, error) {
	return state, []Effect{{Kind: "observed", Data: map[string]any{}}}, nil
}

func TestProfileIdentityIsCapturedAcrossMutationAndSnapshotRestore(t *testing.T) {
	profile := &mutableIDProfile{id: "captured-profile-id"}
	machine, err := NewMachine(profile)
	if err != nil {
		t.Fatal(err)
	}
	profile.id = strings.Repeat("x", MaxStringSize+1)
	if machine.ProfileID() != "captured-profile-id" {
		t.Fatalf("machine profile ID changed with caller object: %q", machine.ProfileID())
	}
	if err := machine.Inject(Stimulus{Kind: "input", Data: map[string]any{}}); err != nil {
		t.Fatalf("mutating the profile object changed machine bounds: %v", err)
	}
	events, err := machine.Step()
	if err != nil {
		t.Fatal(err)
	}
	if len(events) != 1 || events[0].Profile != "captured-profile-id" {
		t.Fatalf("event identity = %#v", events)
	}
	encoded, err := machine.Serialize()
	if err != nil {
		t.Fatal(err)
	}
	if got := machine.Snapshot().Profile; got != "captured-profile-id" {
		t.Fatalf("snapshot identity = %q", got)
	}
	// Restore uses the same profile definition with the identity captured at
	// machine creation; the original caller-owned profile object was mutated.
	restored, err := Restore(&mutableIDProfile{id: "captured-profile-id"}, encoded)
	if err != nil {
		t.Fatalf("snapshot emitted before/after profile mutation did not restore: %v", err)
	}
	if got := mustSerialize(t, restored); !bytes.Equal(got, encoded) {
		t.Fatal("restored machine changed snapshot identity or content")
	}
}

func TestProfileIdentityUsesBoundedJSONStringValidation(t *testing.T) {
	// The shared limit is UTF-16 code units, so 500,000 supplementary-plane
	// characters are exactly at the bound and one more is over it.
	exactID := strings.Repeat("😀", MaxStringSize/2)
	exact, err := NewMachine(&mutableIDProfile{id: exactID})
	if err != nil {
		t.Fatalf("profile ID at UTF-16 limit rejected: %v", err)
	}
	encoded, err := exact.Serialize()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := Restore(&mutableIDProfile{id: exactID}, encoded); err != nil {
		t.Fatalf("snapshot with exact-limit profile ID did not restore: %v", err)
	}

	tooLongID := exactID + "😀"
	tooLong := &mutableIDProfile{id: tooLongID}
	if _, err := NewMachine(tooLong); err == nil || !strings.Contains(err.Error(), "profile ID") {
		t.Fatalf("over-limit profile ID construction error = %v", err)
	}
	if tooLong.initialCalls != 0 {
		t.Fatal("initial state callback ran before profile ID validation")
	}
	if _, err := Replay(tooLong, nil); err == nil || !strings.Contains(err.Error(), "profile ID") {
		t.Fatalf("over-limit profile ID replay error = %v", err)
	}
	if tooLong.initialCalls != 0 {
		t.Fatal("replay called initial state before profile ID validation")
	}
	if _, err := Restore(tooLong, []byte("not-json")); err == nil || !strings.Contains(err.Error(), "profile ID") {
		t.Fatalf("over-limit supplied restore profile ID error = %v", err)
	}
	if tooLong.initialCalls != 0 {
		t.Fatal("restore called initial state before profile ID validation")
	}

	longSnapshot := Snapshot{
		SchemaVersion: SchemaVersion,
		Profile:       tooLongID,
		State:         nil,
		Pending:       []Stimulus{},
		History:       []Stimulus{},
	}
	longBytes, err := json.Marshal(longSnapshot)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := Restore(&mutableIDProfile{id: "valid"}, longBytes); err == nil {
		t.Fatal("serialized over-limit profile ID accepted by restore")
	}
}

type errorProfile struct{}

func (errorProfile) ID() string        { return "profile-error-test" }
func (errorProfile) InitialState() any { return map[string]any{"count": 0} }
func (errorProfile) Transition(state any, _ uint64, _ Stimulus) (any, []Effect, error) {
	state.(map[string]any)["count"] = 1
	return state, nil, errors.New("intentional reducer error")
}

func TestNativeNumbersAndSnapshotTampering(t *testing.T) {
	profile := BatchMonitorProfile{}
	machine, _ := NewMachine(profile)
	if err := machine.Inject(Stimulus{Kind: "job.submit", Data: map[string]any{"id": "native", "serviceTicks": int16(1)}}); err != nil {
		t.Fatal(err)
	}
	if _, err := machine.Step(); err != nil {
		t.Fatal(err)
	}
	encoded, _ := machine.Serialize()
	var forged map[string]any
	if err := json.Unmarshal(encoded, &forged); err != nil {
		t.Fatal(err)
	}
	forged["tick"] = float64(99)
	tampered, _ := json.Marshal(forged)
	if _, err := Restore(profile, tampered); err == nil {
		t.Fatal("forged tick accepted")
	}
	if _, err := machine.Run(math.MaxInt); err == nil {
		t.Fatal("unbounded run accepted")
	}
}

func TestNestedJSONAndStructuredMessageBody(t *testing.T) {
	machine, err := NewMachine(ProtectedMessageSchedulerProfile{})
	if err != nil {
		t.Fatal(err)
	}
	body := map[string]any{"request": "lookup", "arguments": []any{"alpha", 4, nil}}
	for _, stimulus := range []Stimulus{
		{Kind: "task.create", Data: map[string]any{"id": "worker", "quantum": 1}},
		{Kind: "message.send", Data: map[string]any{"to": "worker", "capability": "cap:worker", "body": body}},
	} {
		if err := machine.Inject(stimulus); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := machine.Run(3); err != nil {
		t.Fatal(err)
	}
	events := machine.Events()
	if events[1].Kind != "ipc.enqueued" || events[3].Kind != "ipc.delivered" {
		t.Fatalf("unexpected event order: %#v", events)
	}
	assertJSONEqual(t, events[3].Data["body"], body)
	// Mutating the caller's original body cannot alter the trace after injection.
	body["request"] = "changed"
	if events[3].Data["body"].(map[string]any)["request"] != "lookup" {
		t.Fatal("trace aliased caller data")
	}
}

type failingProfile struct{}

func (failingProfile) ID() string        { return "failure-test" }
func (failingProfile) InitialState() any { return map[string]any{"count": 0} }
func (failingProfile) Transition(state any, _ uint64, _ Stimulus) (any, []Effect, error) {
	state.(map[string]any)["count"] = 9
	return state, []Effect{{Kind: "bad", Data: map[string]any{"value": math.NaN()}}}, nil
}

func TestInvalidReducerOutputCannotPartiallyCommit(t *testing.T) {
	machine, err := NewMachine(failingProfile{})
	if err != nil {
		t.Fatal(err)
	}
	before, err := machine.Serialize()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := machine.Step(); err == nil {
		t.Fatal("invalid effect accepted")
	}
	after, _ := machine.Serialize()
	if !bytes.Equal(before, after) || machine.Tick() != 0 {
		t.Fatalf("failed transition committed: %s", after)
	}
}

func TestSnapshotPendingStimulusAndProfileMismatch(t *testing.T) {
	profile := BatchMonitorProfile{}
	machine, _ := NewMachine(profile)
	if err := machine.Inject(Stimulus{Kind: "job.submit", Data: map[string]any{"id": "pending", "serviceTicks": "1"}}); err != nil {
		t.Fatal(err)
	}
	encoded, _ := machine.Serialize()
	restored, err := Restore(profile, encoded)
	if err != nil {
		t.Fatal(err)
	}
	_, _ = machine.Run(2)
	_, _ = restored.Run(2)
	left, _ := machine.Serialize()
	right, _ := restored.Serialize()
	if !bytes.Equal(left, right) {
		t.Fatalf("pending stimuli diverged: %s != %s", left, right)
	}
	if _, err := Restore(ProtectedMessageSchedulerProfile{}, encoded); err == nil {
		t.Fatal("profile mismatch accepted")
	}
}

func TestInvalidJSONInputsAreRejectedWithoutQueueMutation(t *testing.T) {
	machine, _ := NewMachine(BatchMonitorProfile{})
	before, _ := machine.Serialize()
	for _, value := range []any{math.NaN(), func() {}, map[string]any{"bad": math.Inf(1)}} {
		if err := machine.Inject(Stimulus{Kind: "invalid", Data: map[string]any{"payload": value}}); err == nil {
			t.Fatalf("accepted unsupported value %#v", value)
		}
	}
	after, _ := machine.Serialize()
	if !bytes.Equal(before, after) {
		t.Fatal("invalid inputs mutated machine")
	}
}

func TestProfileIntegerInputsMatchPortableNumberRange(t *testing.T) {
	for _, test := range []struct {
		profile Profile
		input   Stimulus
	}{
		{BatchMonitorProfile{}, Stimulus{Kind: "job.submit", Data: map[string]any{"id": "too-large", "serviceTicks": float64(1e100)}}},
		{ProtectedMessageSchedulerProfile{}, Stimulus{Kind: "task.create", Data: map[string]any{"id": "too-large", "quantum": float64(9_007_199_254_740_992)}}},
	} {
		machine, err := NewMachine(test.profile)
		if err != nil {
			t.Fatal(err)
		}
		if err := machine.Inject(test.input); err != nil {
			t.Fatal(err)
		}
		if _, err := machine.Step(); err != nil {
			t.Fatal(err)
		}
		events := machine.Events()
		if len(events) != 1 || events[0].Kind != "job.rejected" && events[0].Kind != "task.rejected" {
			t.Fatalf("unsafe integer input was not rejected: %#v", events)
		}
	}
}

func assertJSONEqual(t *testing.T, actual, expected any) {
	t.Helper()
	left, err := json.Marshal(actual)
	if err != nil {
		t.Fatal(err)
	}
	right, err := json.Marshal(expected)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(left, right) {
		t.Fatalf("JSON values differ:\nactual:   %s\nexpected: %s", left, right)
	}
}

type fixedStateProfile struct {
	state any
}

func (p fixedStateProfile) ID() string        { return "snapshot-bound-test" }
func (p fixedStateProfile) InitialState() any { return p.state }
func (p fixedStateProfile) Transition(any, uint64, Stimulus) (any, []Effect, error) {
	return p.state, nil, nil
}

type noOpProfile struct{}

func (noOpProfile) ID() string        { return "snapshot-bound-test" }
func (noOpProfile) InitialState() any { return nil }
func (noOpProfile) Transition(state any, _ uint64, _ Stimulus) (any, []Effect, error) {
	return state, nil, nil
}

type candidateStateProfile struct{ next any }

func (*candidateStateProfile) ID() string        { return "snapshot-bound-test" }
func (*candidateStateProfile) InitialState() any { return nil }
func (p *candidateStateProfile) Transition(any, uint64, Stimulus) (any, []Effect, error) {
	return p.next, nil, nil
}

func TestSnapshotEnvelopeAcceptsExactNodeLimitAndRestores(t *testing.T) {
	// Snapshot overhead is six nodes: the envelope object, three scalar
	// metadata values, and the pending/history array roots. State includes its
	// own root. 99,993 null array members therefore make exactly 100,000 nodes.
	state := make([]any, MaxJSONNodes-7)
	machine, err := NewMachine(fixedStateProfile{state: state})
	if err != nil {
		t.Fatalf("exact-limit state rejected: %v", err)
	}
	encoded, err := machine.Serialize()
	if err != nil {
		t.Fatal(err)
	}
	restored, err := Restore(fixedStateProfile{state: state}, encoded)
	if err != nil {
		t.Fatalf("exact-limit snapshot did not restore: %v", err)
	}
	if !bytes.Equal(encoded, mustSerialize(t, restored)) {
		t.Fatal("exact-limit snapshot changed during restore")
	}
}

func TestSnapshotEnvelopeRejectsOneOverInitialAndCumulativePending(t *testing.T) {
	if _, err := NewMachine(fixedStateProfile{state: make([]any, MaxJSONNodes-6)}); err == nil {
		t.Fatal("one-over initial state accepted")
	}

	machine, err := NewMachine(noOpProfile{})
	if err != nil {
		t.Fatal(err)
	}
	stimulus := Stimulus{Kind: "x", Data: map[string]any{}}
	// Each full stimulus object has three value nodes: object, kind, data.
	// The empty machine snapshot has seven nodes, so this reaches exactly 100k.
	for i := 0; i < (MaxJSONNodes-7)/3; i++ {
		if err := machine.Inject(stimulus); err != nil {
			t.Fatalf("pending item %d rejected before exact limit: %v", i, err)
		}
	}
	before := mustSerialize(t, machine)
	if err := machine.Inject(stimulus); err == nil {
		t.Fatal("cumulative one-over pending queue accepted")
	}
	if after := mustSerialize(t, machine); !bytes.Equal(before, after) {
		t.Fatal("failed pending injection changed the snapshot")
	}
	if _, err := Restore(noOpProfile{}, before); err != nil {
		t.Fatalf("exact-limit pending snapshot did not restore: %v", err)
	}
}

func TestSnapshotEnvelopeBoundsCumulativeHistoryAndFailedStepIsAtomic(t *testing.T) {
	machine, err := NewMachine(noOpProfile{})
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < (MaxJSONNodes-7)/3; i++ {
		if _, err := machine.Step(); err != nil {
			t.Fatalf("history transition %d rejected before exact limit: %v", i, err)
		}
	}
	if machine.Tick() != uint64((MaxJSONNodes-7)/3) {
		t.Fatalf("tick = %d", machine.Tick())
	}
	before := mustSerialize(t, machine)
	if _, err := machine.Step(); err == nil {
		t.Fatal("one-over history transition accepted")
	}
	if machine.Tick() != uint64((MaxJSONNodes-7)/3) || !bytes.Equal(before, mustSerialize(t, machine)) {
		t.Fatal("failed history transition changed tick or snapshot")
	}
}

func TestSnapshotCandidateGrowthIsCheckedBeforeCommit(t *testing.T) {
	for _, test := range []struct {
		name       string
		stateItems int
		wantAccept bool
	}{
		{name: "exact limit", stateItems: MaxJSONNodes - 10, wantAccept: true},
		{name: "one over", stateItems: MaxJSONNodes - 9, wantAccept: false},
	} {
		t.Run(test.name, func(t *testing.T) {
			profile := &candidateStateProfile{}
			machine, err := NewMachine(profile)
			if err != nil {
				t.Fatal(err)
			}
			if err := machine.Inject(Stimulus{Kind: "candidate.grow", Data: map[string]any{}}); err != nil {
				t.Fatal(err)
			}
			before := mustSerialize(t, machine)
			profile.next = make([]any, test.stateItems)
			_, err = machine.Step()
			if test.wantAccept {
				if err != nil {
					t.Fatalf("exact candidate rejected: %v", err)
				}
				if machine.Tick() != 1 {
					t.Fatalf("successful candidate tick = %d", machine.Tick())
				}
				return
			}
			if err == nil {
				t.Fatal("one-over candidate accepted")
			}
			if machine.Tick() != 0 || !bytes.Equal(before, mustSerialize(t, machine)) {
				t.Fatal("rejected candidate changed tick or snapshot")
			}
		})
	}
}

func TestSnapshotDepthIncludesEnvelopeAndStimulusContainers(t *testing.T) {
	makeNested := func(levels int) any {
		var value any
		for i := 0; i < levels; i++ {
			value = []any{value}
		}
		return value
	}
	if _, err := NewMachine(fixedStateProfile{state: makeNested(MaxJSONDepth)}); err == nil {
		t.Fatal("state at depth 65 in the envelope accepted")
	}
	depthState := makeNested(MaxJSONDepth - 1)
	if _, err := NewMachine(fixedStateProfile{state: depthState}); err != nil {
		t.Fatalf("state at envelope depth limit rejected: %v", err)
	}
	depthProfile := fixedStateProfile{state: depthState}
	depthMachine, _ := NewMachine(depthProfile)
	depthBytes := mustSerialize(t, depthMachine)
	if _, err := Restore(depthProfile, depthBytes); err != nil {
		t.Fatalf("exact-depth snapshot failed restore: %v", err)
	}
	tooDeepBytes, err := json.Marshal(Snapshot{SchemaVersion: SchemaVersion, Profile: "snapshot-bound-test", State: makeNested(MaxJSONDepth), Pending: []Stimulus{}, History: []Stimulus{}})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := Restore(noOpProfile{}, tooDeepBytes); err == nil {
		t.Fatal("restore accepted a snapshot one level beyond the envelope depth limit")
	}

	machine, err := NewMachine(noOpProfile{})
	if err != nil {
		t.Fatal(err)
	}
	data := any("leaf")
	for i := 0; i < MaxJSONDepth-2; i++ {
		data = []any{data}
	}
	if err := machine.Inject(Stimulus{Kind: "x", Data: map[string]any{"value": data}}); err == nil {
		t.Fatal("stimulus whose enclosing snapshot exceeds depth limit accepted")
	}
	data = any("leaf")
	for i := 0; i < MaxJSONDepth-4; i++ {
		data = []any{data}
	}
	if err := machine.Inject(Stimulus{Kind: "x", Data: map[string]any{"value": data}}); err != nil {
		t.Fatalf("stimulus at exact envelope depth limit rejected: %v", err)
	}
	if _, err := Restore(noOpProfile{}, mustSerialize(t, machine)); err != nil {
		t.Fatalf("exact-depth pending stimulus failed restore: %v", err)
	}
}

func TestRestoreCountsUnknownSerializedValues(t *testing.T) {
	items := make([]Stimulus, (MaxJSONNodes-7)/3+1)
	for i := range items {
		items[i] = Stimulus{Kind: "x", Data: map[string]any{}}
	}
	encoded, err := json.Marshal(Snapshot{SchemaVersion: SchemaVersion, Profile: "snapshot-bound-test", State: nil, Pending: items, History: []Stimulus{}})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := Restore(noOpProfile{}, encoded); err == nil {
		t.Fatal("one-over serialized envelope accepted")
	}
	duplicateKey := []byte(`{"schemaVersion":1,"profile":"snapshot-bound-test","tick":0,"state":null,"pending":[],"history":[],"extra":[],"extra":[` + strings.Repeat("null,", MaxJSONNodes) + `null]}`)
	if _, err := Restore(noOpProfile{}, duplicateKey); err == nil {
		t.Fatal("over-limit values under duplicate serialized key were ignored")
	}
}

func TestSnapshotNodeBoundsDoNotAddAggregateTextLimit(t *testing.T) {
	machine, err := NewMachine(noOpProfile{})
	if err != nil {
		t.Fatal(err)
	}
	text := strings.Repeat("x", MaxStringSize)
	for i := 0; i < 11; i++ {
		if err := machine.Inject(Stimulus{Kind: "text.payload", Data: map[string]any{"payload": text}}); err != nil {
			t.Fatalf("individually bounded stimulus %d rejected: %v", i, err)
		}
	}
	encoded := mustSerialize(t, machine)
	if len(encoded) <= MaxTextSize {
		t.Fatalf("test snapshot text is only %d bytes", len(encoded))
	}
	if _, err := Restore(noOpProfile{}, encoded); err != nil {
		t.Fatalf("snapshot with separately bounded strings over aggregate 10M rejected: %v", err)
	}
}

func mustSerialize(t *testing.T, machine *Machine) []byte {
	t.Helper()
	encoded, err := machine.Serialize()
	if err != nil {
		t.Fatal(err)
	}
	return encoded
}
