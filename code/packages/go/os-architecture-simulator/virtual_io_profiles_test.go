package ossimulator

import (
	"bytes"
	"encoding/json"
	"fmt"
	"reflect"
	"testing"
)

func TestVirtualIOProfilesAcceptIdleLogicalTicks(t *testing.T) {
	profiles := []Profile{VirtualReadinessProfile{}, VirtualCompletionProfile{}}
	for _, profile := range profiles {
		t.Run(profile.ID(), func(t *testing.T) {
			stepped, err := NewMachine(profile)
			if err != nil {
				t.Fatal(err)
			}
			run, err := NewMachine(profile)
			if err != nil {
				t.Fatal(err)
			}
			drained, err := NewMachine(profile)
			if err != nil {
				t.Fatal(err)
			}
			initialState := stepped.State()

			stepEffects, err := stepped.Step()
			if err != nil {
				t.Fatalf("empty step: %v", err)
			}
			runEffects, err := run.Run(1)
			if err != nil {
				t.Fatalf("empty run(1): %v", err)
			}
			if len(stepEffects) != 0 || len(runEffects) != 0 {
				t.Fatalf("idle transition emitted effects: step=%#v run=%#v", stepEffects, runEffects)
			}
			drainEffects, err := drained.Run(3)
			if err != nil || len(drainEffects) != 0 {
				t.Fatalf("draining three idle transitions: effects=%#v err=%v", drainEffects, err)
			}
			if drained.Tick() != 3 || len(drained.Snapshot().History) != 3 || !reflect.DeepEqual(initialState, drained.State()) {
				t.Fatalf("idle drain did not record three state-preserving logical ticks: tick=%d state=%#v history=%#v", drained.Tick(), drained.State(), drained.Snapshot().History)
			}
			if stepped.Tick() != 1 || run.Tick() != 1 || !reflect.DeepEqual(initialState, stepped.State()) || !reflect.DeepEqual(initialState, run.State()) {
				t.Fatalf("idle transition changed logical/profile state: step tick=%d state=%#v; run tick=%d state=%#v", stepped.Tick(), stepped.State(), run.Tick(), run.State())
			}
			for _, stimulus := range stepped.Snapshot().History {
				if stimulus.Kind != "clock.tick" || len(stimulus.Data) != 0 {
					t.Fatalf("unexpected synthesized history entry: %#v", stimulus)
				}
			}
			if len(stepped.Snapshot().History) != 1 {
				t.Fatalf("idle history length = %d", len(stepped.Snapshot().History))
			}

			encoded, err := stepped.Serialize()
			if err != nil {
				t.Fatal(err)
			}
			restored, err := Restore(profile, encoded)
			if err != nil {
				t.Fatalf("restore idle history: %v", err)
			}
			if effects, err := restored.Step(); err != nil || len(effects) != 0 {
				t.Fatalf("restored idle step: effects=%#v err=%v", effects, err)
			}
			if restored.Tick() != 2 || !reflect.DeepEqual(initialState, restored.State()) || len(restored.Snapshot().History) != 2 {
				t.Fatalf("restored idle step changed profile state or missed logical tick: tick=%d state=%#v history=%#v", restored.Tick(), restored.State(), restored.Snapshot().History)
			}

			malformed, err := NewMachine(profile)
			if err != nil {
				t.Fatal(err)
			}
			if err := malformed.Inject(Stimulus{Kind: "clock.tick", Data: map[string]any{"unexpected": true}}); err != nil {
				t.Fatal(err)
			}
			before, err := malformed.Serialize()
			if err != nil {
				t.Fatal(err)
			}
			if _, err := malformed.Step(); err == nil {
				t.Fatal("clock.tick with extra data was accepted")
			}
			after, err := malformed.Serialize()
			if err != nil {
				t.Fatal(err)
			}
			if !bytes.Equal(before, after) {
				t.Fatalf("malformed clock.tick partially changed machine: before=%s after=%s", before, after)
			}
		})
	}
}

func TestVirtualReadinessSemanticRejectionCommitsOnlyAnEffect(t *testing.T) {
	machine, err := NewMachine(VirtualReadinessProfile{})
	if err != nil {
		t.Fatal(err)
	}
	before := machine.State()
	if err := machine.Inject(Stimulus{Kind: "descriptor.close", Data: map[string]any{"id": "missing"}}); err != nil {
		t.Fatal(err)
	}
	events, err := machine.Step()
	if err != nil {
		t.Fatal(err)
	}
	if machine.Tick() != 1 || !reflect.DeepEqual(before, machine.State()) {
		t.Fatalf("semantic rejection changed state or failed to tick: tick=%d", machine.Tick())
	}
	if len(events) != 1 || events[0].Kind != "io.rejected" ||
		events[0].Data["operation"] != "descriptor.close" ||
		events[0].Data["reason"] != "unknown-descriptor" {
		t.Fatalf("unexpected rejection event: %#v", events)
	}
}

func TestVirtualCompletionMalformedKnownInputIsAtomic(t *testing.T) {
	machine, err := NewMachine(VirtualCompletionProfile{})
	if err != nil {
		t.Fatal(err)
	}
	if err := machine.Inject(Stimulus{Kind: "clock.advance", Data: map[string]any{"to": 1, "extra": true}}); err != nil {
		t.Fatal(err)
	}
	before, err := machine.Serialize()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := machine.Step(); err == nil {
		t.Fatal("extra operation field was accepted")
	}
	after, err := machine.Serialize()
	if err != nil {
		t.Fatal(err)
	}
	if string(before) != string(after) {
		t.Fatalf("malformed operation changed machine:\nbefore %s\nafter  %s", before, after)
	}
}

func TestVirtualCompletionDecimalIntegralAndBooleanBoundaries(t *testing.T) {
	profile := VirtualCompletionProfile{}
	for _, item := range []any{float64(1), int(1), uint64(1)} {
		value, err := virtualInteger(item, "test")
		if err != nil || value != 1 {
			t.Fatalf("integral %T value rejected: %d %v", item, value, err)
		}
	}
	for _, item := range []any{true, float64(1.5), float64(-1), float64(9_007_199_254_740_992)} {
		if _, err := virtualInteger(item, "test"); err == nil {
			t.Errorf("invalid numeric input %v accepted", item)
		}
	}
	// A JSON decode uses float64; ensure the portable snapshot representation
	// emitted by this profile round-trips through that ordinary consumer type.
	encoded, err := json.Marshal(profile.InitialState())
	if err != nil {
		t.Fatal(err)
	}
	var decoded any
	if err := json.Unmarshal(encoded, &decoded); err != nil {
		t.Fatal(err)
	}
	if _, err := parseCompletionState(decoded); err != nil {
		t.Fatalf("initial completion state did not round-trip: %v", err)
	}
}

func TestVirtualReadinessByteBoundPrecedesDescriptorLookup(t *testing.T) {
	profile := VirtualReadinessProfile{}
	state := profile.InitialState()
	_, _, err := profile.Transition(state, 1, Stimulus{
		Kind: "readiness.inject",
		Data: map[string]any{"id": "missing", "bytes": float64(virtualMaxBytes + 1)},
	})
	if err == nil {
		t.Fatal("out-of-range bytes passed input validation")
	}
	_, effects, err := profile.Transition(state, 1, Stimulus{
		Kind: "readiness.inject",
		Data: map[string]any{"id": "missing", "bytes": float64(1)},
	})
	if err != nil {
		t.Fatal(err)
	}
	if len(effects) != 1 || effects[0].Kind != "io.rejected" ||
		effects[0].Data["reason"] != "unknown-descriptor" {
		t.Fatalf("wrong semantic error ordering: %#v", effects)
	}
}

func TestVirtualCompletionStateRejectsOverduePendingRequest(t *testing.T) {
	_, err := parseCompletionState(map[string]any{
		"now":            float64(2),
		"descriptors":    []any{map[string]any{"id": "device-a"}},
		"issuedRequests": []any{"request-a"},
		"pending": []any{map[string]any{
			"id": "request-a", "descriptor": "device-a", "operation": "read",
			"dueAt": float64(2), "resultBytes": float64(1),
		}},
		"completions": []any{},
	})
	if err == nil {
		t.Fatal("due request remained pending after time advanced")
	}
}

func TestVirtualCompletionDescriptorSnapshotUsesRecordsAndRestores(t *testing.T) {
	profile := VirtualCompletionProfile{}
	machine, err := NewMachine(profile)
	if err != nil {
		t.Fatal(err)
	}
	stepVirtual(t, machine, Stimulus{Kind: "descriptor.open", Data: map[string]any{"id": "device-a"}})
	wantDescriptors := []any{map[string]any{"id": "device-a"}}
	if got := machine.State().(map[string]any)["descriptors"]; !reflect.DeepEqual(got, wantDescriptors) {
		t.Fatalf("completion descriptors=%#v, want records %#v", got, wantDescriptors)
	}

	encoded, err := machine.Serialize()
	if err != nil {
		t.Fatal(err)
	}
	restored, err := Restore(profile, encoded)
	if err != nil {
		t.Fatalf("restore open descriptor: %v", err)
	}
	if !reflect.DeepEqual(restored.State(), machine.State()) {
		t.Fatalf("restored state=%#v, want %#v", restored.State(), machine.State())
	}
	if got, err := parseCompletionState(restored.State()); err != nil || len(got.Descriptors) != 1 || got.Descriptors[0] != "device-a" {
		t.Fatalf("restored descriptor record did not parse: %#v, err=%v", got, err)
	}
	stepVirtual(t, machine, Stimulus{Kind: "descriptor.close", Data: map[string]any{"id": "device-a"}})
	stepVirtual(t, restored, Stimulus{Kind: "descriptor.close", Data: map[string]any{"id": "device-a"}})
	if !reflect.DeepEqual(restored.State(), machine.State()) || !reflect.DeepEqual(restored.Events(), machine.Events()) {
		t.Fatalf("restored close suffix differs: restored=%#v events=%#v; original=%#v events=%#v", restored.State(), restored.Events(), machine.State(), machine.Events())
	}

	invalid := map[string]any{
		"now": uint64(0), "descriptors": []any{"device-a"},
		"issuedRequests": []any{}, "pending": []any{}, "completions": []any{},
	}
	if _, err := parseCompletionState(invalid); err == nil {
		t.Fatal("legacy string descriptor representation accepted")
	}
}

func TestVirtualCompletionStateRejectsInconsistentQueues(t *testing.T) {
	request := func(id, descriptor string, dueAt uint64) any {
		return map[string]any{
			"id": id, "descriptor": descriptor, "operation": "read",
			"dueAt": dueAt, "resultBytes": uint64(1),
		}
	}
	tests := []struct {
		name  string
		state map[string]any
	}{
		{
			name: "pending descriptor must remain open",
			state: map[string]any{
				"now": uint64(0), "descriptors": []any{},
				"issuedRequests": []any{"r1"},
				"pending":        []any{request("r1", "closed", 1)}, "completions": []any{},
			},
		},
		{
			name: "completion deadline must have passed",
			state: map[string]any{
				"now": uint64(0), "descriptors": []any{map[string]any{"id": "d1"}},
				"issuedRequests": []any{"r1"}, "pending": []any{},
				"completions": []any{request("r1", "d1", 1)},
			},
		},
		{
			name: "queue records must be issued",
			state: map[string]any{
				"now": uint64(1), "descriptors": []any{map[string]any{"id": "d1"}},
				"issuedRequests": []any{}, "pending": []any{},
				"completions": []any{request("r1", "d1", 1)},
			},
		},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			if _, err := parseCompletionState(test.state); err == nil {
				t.Fatal("inconsistent queue state accepted")
			}
		})
	}
}

func TestVirtualRequestOrderingUsesDeadlineThenIdentifier(t *testing.T) {
	requests := []virtualRequest{
		{ID: "z", DueAt: 2}, {ID: "b", DueAt: 1}, {ID: "a", DueAt: 1},
	}
	sortRequests(requests)
	want := []string{"a", "b", "z"}
	for index, request := range requests {
		if request.ID != want[index] {
			t.Fatalf("request[%d]=%q, want %q", index, request.ID, want[index])
		}
	}
}

func TestVirtualCompletionRejectsMalformedRequestRecords(t *testing.T) {
	request := map[string]any{
		"id": "r1", "descriptor": "d1", "operation": "read",
		"dueAt": uint64(1), "resultBytes": uint64(0),
	}
	tests := []struct {
		name   string
		mutate func(map[string]any)
	}{
		{name: "unsupported operation", mutate: func(value map[string]any) { value["operation"] = "flush" }},
		{name: "fractional deadline", mutate: func(value map[string]any) { value["dueAt"] = 1.5 }},
		{name: "oversized result", mutate: func(value map[string]any) { value["resultBytes"] = uint64(virtualMaxBytes + 1) }},
		{name: "extra field", mutate: func(value map[string]any) { value["extra"] = true }},
		{name: "invalid identifier", mutate: func(value map[string]any) { value["id"] = "bad id" }},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			copy := make(map[string]any, len(request)+1)
			for key, value := range request {
				copy[key] = value
			}
			test.mutate(copy)
			state := map[string]any{
				"now": uint64(0), "descriptors": []any{map[string]any{"id": "d1"}},
				"issuedRequests": []any{"r1"}, "pending": []any{copy},
				"completions": []any{},
			}
			if _, err := parseCompletionState(state); err == nil {
				t.Fatal("malformed request state accepted")
			}
		})
	}
}

func TestVirtualReadinessDuplicateAndByteLimitPrecedence(t *testing.T) {
	profile := VirtualReadinessProfile{}
	descriptors := make([]any, virtualMaxDescs)
	for index := range descriptors {
		descriptors[index] = map[string]any{
			"id": fmt.Sprintf("d%02d", index), "interest": []any{"read"},
			"readableBytes": float64(0), "writable": false,
		}
	}
	state := map[string]any{"descriptors": descriptors}
	_, effects, err := profile.Transition(state, 1, Stimulus{
		Kind: "descriptor.open",
		Data: map[string]any{"id": "d00", "interest": []any{"read"}, "writable": false},
	})
	if err != nil || rejectionReason(effects) != "duplicate-descriptor" {
		t.Fatalf("duplicate must precede capacity: effects=%#v err=%v", effects, err)
	}

	fullBytes := map[string]any{"descriptors": []any{map[string]any{
		"id": "device-a", "interest": []any{"read"},
		"readableBytes": float64(virtualMaxBytes), "writable": false,
	}}}
	_, effects, err = profile.Transition(fullBytes, 1, Stimulus{
		Kind: "readiness.inject", Data: map[string]any{"id": "device-a", "bytes": float64(1)},
	})
	if err != nil || rejectionReason(effects) != "byte-limit" {
		t.Fatalf("byte total overflow must reject atomically: effects=%#v err=%v", effects, err)
	}
}

func TestVirtualCompletionSemanticPrecedence(t *testing.T) {
	profile := VirtualCompletionProfile{}
	busyState := map[string]any{
		"now": float64(0), "descriptors": []any{map[string]any{"id": "device-a"}},
		"issuedRequests": []any{"request-a"},
		"pending": []any{map[string]any{
			"id": "request-a", "descriptor": "device-a", "operation": "read",
			"dueAt": float64(1), "resultBytes": float64(0),
		}}, "completions": []any{},
	}
	_, effects, err := profile.Transition(busyState, 1, Stimulus{
		Kind: "descriptor.close", Data: map[string]any{"id": "device-a"},
	})
	if err != nil || rejectionReason(effects) != "descriptor-busy" {
		t.Fatalf("close with pending request: effects=%#v err=%v", effects, err)
	}
	_, effects, err = profile.Transition(busyState, 1, Stimulus{
		Kind: "request.submit", Data: map[string]any{
			"id": "request-a", "descriptor": "missing", "operation": "read",
			"delay": float64(1), "resultBytes": float64(0),
		},
	})
	if err != nil || rejectionReason(effects) != "duplicate-request" {
		t.Fatalf("duplicate request must precede unknown descriptor: effects=%#v err=%v", effects, err)
	}

	base := map[string]any{
		"descriptors": []any{map[string]any{"id": "device-a"}}, "issuedRequests": []any{},
		"pending": []any{}, "completions": []any{},
	}
	timeOverflow := map[string]any{"now": float64(virtualSafeInteger)}
	for key, value := range base {
		timeOverflow[key] = value
	}
	_, effects, err = profile.Transition(timeOverflow, 1, submitStimulus("new-request", "device-a"))
	if err != nil || rejectionReason(effects) != "time-overflow" {
		t.Fatalf("time overflow: effects=%#v err=%v", effects, err)
	}

	issued := make([]any, virtualMaxRequests)
	for index := range issued {
		issued[index] = fmt.Sprintf("r%03d", index)
	}
	requestLimit := map[string]any{"now": float64(0)}
	for key, value := range base {
		requestLimit[key] = value
	}
	requestLimit["issuedRequests"] = issued
	_, effects, err = profile.Transition(requestLimit, 1, submitStimulus("zzz", "device-a"))
	if err != nil || rejectionReason(effects) != "request-limit" {
		t.Fatalf("request limit: effects=%#v err=%v", effects, err)
	}
}

func TestVirtualReadinessPollConsumeAndReopen(t *testing.T) {
	machine, err := NewMachine(VirtualReadinessProfile{})
	if err != nil {
		t.Fatal(err)
	}
	sequence := []Stimulus{
		{Kind: "descriptor.open", Data: map[string]any{"id": "socket-a", "interest": []any{"read", "write"}, "writable": true}},
		{Kind: "readiness.inject", Data: map[string]any{"id": "socket-a", "bytes": 2}},
		{Kind: "readiness.poll", Data: map[string]any{"maxEvents": 1}},
		{Kind: "read.consume", Data: map[string]any{"id": "socket-a", "bytes": 1}},
		{Kind: "readiness.set-writable", Data: map[string]any{"id": "socket-a", "writable": false}},
		{Kind: "read.consume", Data: map[string]any{"id": "socket-a", "bytes": 1}},
		{Kind: "readiness.poll", Data: map[string]any{"maxEvents": 1}},
		{Kind: "read.consume", Data: map[string]any{"id": "socket-a", "bytes": 0}},
		{Kind: "descriptor.close", Data: map[string]any{"id": "socket-a"}},
		{Kind: "descriptor.open", Data: map[string]any{"id": "socket-a", "interest": []any{"write"}, "writable": false}},
		{Kind: "readiness.poll", Data: map[string]any{"maxEvents": 1}},
		{Kind: "readiness.poll", Data: map[string]any{"maxEvents": 0}},
	}
	want := []string{
		"descriptor.opened", "readiness.injected", "io.ready", "read.consumed",
		"readiness.writable-set", "read.consumed", "io.poll.empty", "read.consumed",
		"descriptor.closed", "descriptor.opened", "io.poll.empty", "io.rejected",
	}
	for index, stimulus := range sequence {
		events := stepVirtual(t, machine, stimulus)
		if len(events) != 1 || events[0].Kind != want[index] {
			t.Fatalf("step %d kind=%q: events=%#v", index, stimulus.Kind, events)
		}
	}
	if machine.Tick() != uint64(len(sequence)) {
		t.Fatalf("tick=%d, want %d", machine.Tick(), len(sequence))
	}
}

func TestVirtualCompletionDequeueAndCancelLifecycle(t *testing.T) {
	machine, err := NewMachine(VirtualCompletionProfile{})
	if err != nil {
		t.Fatal(err)
	}
	sequence := []Stimulus{
		{Kind: "descriptor.open", Data: map[string]any{"id": "device-a"}},
		{Kind: "request.submit", Data: map[string]any{"id": "request-a", "descriptor": "device-a", "operation": "read", "delay": 2, "resultBytes": 1}},
		{Kind: "request.cancel", Data: map[string]any{"id": "request-a"}},
		{Kind: "completion.dequeue", Data: map[string]any{"maxItems": 0}},
		{Kind: "request.submit", Data: map[string]any{"id": "request-b", "descriptor": "device-a", "operation": "write", "delay": 1, "resultBytes": 3}},
		{Kind: "clock.advance", Data: map[string]any{"to": 1}},
		{Kind: "completion.dequeue", Data: map[string]any{"maxItems": 1}},
		{Kind: "request.cancel", Data: map[string]any{"id": "request-b"}},
		{Kind: "descriptor.close", Data: map[string]any{"id": "device-a"}},
		{Kind: "descriptor.open", Data: map[string]any{"id": "device-a"}},
		{Kind: "completion.dequeue", Data: map[string]any{"maxItems": 1}},
	}
	want := [][]string{
		{"descriptor.opened"}, {"io.request-submitted"}, {"io.request-cancelled"},
		{"io.rejected"}, {"io.request-submitted"},
		{"clock.advanced", "io.completion-enqueued"}, {"io.completion-dequeued"},
		{"io.rejected"}, {"descriptor.closed"}, {"descriptor.opened"},
		{"io.completion.empty"},
	}
	for index, stimulus := range sequence {
		events := stepVirtual(t, machine, stimulus)
		if len(events) != len(want[index]) {
			t.Fatalf("step %d kind=%q: events=%#v", index, stimulus.Kind, events)
		}
		for eventIndex, event := range events {
			if event.Kind != want[index][eventIndex] {
				t.Fatalf("step %d kind=%q: events=%#v", index, stimulus.Kind, events)
			}
		}
	}
	if machine.Tick() != uint64(len(sequence)) {
		t.Fatalf("tick=%d, want %d", machine.Tick(), len(sequence))
	}
}

func stepVirtual(t *testing.T, machine *Machine, stimulus Stimulus) []TraceEvent {
	t.Helper()
	if err := machine.Inject(stimulus); err != nil {
		t.Fatalf("inject %q: %v", stimulus.Kind, err)
	}
	events, err := machine.Step()
	if err != nil {
		t.Fatalf("step %q: %v", stimulus.Kind, err)
	}
	return events
}

func submitStimulus(id, descriptor string) Stimulus {
	return Stimulus{Kind: "request.submit", Data: map[string]any{
		"id": id, "descriptor": descriptor, "operation": "read",
		"delay": float64(1), "resultBytes": float64(0),
	}}
}

func rejectionReason(effects []Effect) any {
	if len(effects) != 1 || effects[0].Kind != "io.rejected" {
		return nil
	}
	return effects[0].Data["reason"]
}
