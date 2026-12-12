package gmnaamonitor

import (
	"encoding/json"
	"reflect"
	"testing"

	ossimulator "github.com/adhithyan15/coding-adventures/code/packages/go/os-architecture-simulator"
)

func TestInitialStateAndIdleSubmission(t *testing.T) {
	machine, err := ossimulator.NewMachine(Profile{})
	if err != nil {
		t.Fatal(err)
	}
	if machine.ProfileID() != ProfileID || machine.Tick() != 0 {
		t.Fatalf("machine identity/tick = %q/%d", machine.ProfileID(), machine.Tick())
	}
	want := map[string]any{
		"phase": "idle", "batchId": nil, "jobs": []any{}, "nextJobIndex": float64(0),
		"binaryRecords": []any{}, "decimalRecords": []any{},
	}
	assertJSONEqual(t, machine.State(), want)
	if err := machine.Inject(ossimulator.Stimulus{Kind: "batch.submit", Data: validBatch()}); err != nil {
		t.Fatal(err)
	}
	events, err := machine.Step()
	if err != nil {
		t.Fatal(err)
	}
	if len(events) != 1 || events[0].Kind != "batch.accepted" || events[0].Tick != 1 {
		t.Fatalf("submit events = %#v", events)
	}
}

func TestBatchValidationPrecedence(t *testing.T) {
	tests := []struct {
		name   string
		data   map[string]any
		reason string
	}{
		{"malformed envelope", map[string]any{"batchId": ""}, "malformed-batch"},
		{"empty jobs", map[string]any{"batchId": "B", "jobs": []any{}}, "invalid-job-count"},
		{"duplicate before core map", batchWithJobs(job(false, "A"), job(false, "A")), "duplicate-job-id"},
		{"core map required", batchWithJobs(job(false, "A")), "core-map-required"},
		{"deck item shape", batchWithJobs(jobWithItems(true, "A", []any{map[string]any{"kind": "unknown"}})), "invalid-deck-items"},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			machine := mustMachine(t)
			if err := machine.Inject(ossimulator.Stimulus{Kind: "batch.submit", Data: test.data}); err != nil {
				t.Fatal(err)
			}
			events, err := machine.Step()
			if err != nil {
				t.Fatal(err)
			}
			if len(events) != 1 || events[0].Kind != "batch.rejected" || events[0].Data["reason"] != test.reason {
				t.Fatalf("events = %#v, want rejection %q", events, test.reason)
			}
			state := machine.State().(map[string]any)
			if state["phase"] != "idle" || machine.Tick() != 1 {
				t.Fatalf("rejection changed state or skipped machine tick: %#v tick=%d", state, machine.Tick())
			}
		})
	}
}

func TestResultRejectionsPreserveProfileState(t *testing.T) {
	machine := mustMachine(t)
	for _, stimulus := range []ossimulator.Stimulus{
		{Kind: "batch.submit", Data: validBatch()},
		{Kind: "clock.tick", Data: map[string]any{}},
	} {
		if err := machine.Inject(stimulus); err != nil {
			t.Fatal(err)
		}
		if _, err := machine.Step(); err != nil {
			t.Fatal(err)
		}
	}
	before := machine.State()
	for _, test := range []struct {
		name     string
		stimulus ossimulator.Stimulus
		reason   string
	}{
		{"wrong next", ossimulator.Stimulus{Kind: "job.result", Data: map[string]any{"jobId": "NOT/NEXT", "outcome": "failure"}}, "job-id-not-next"},
		{"bad outcome", ossimulator.Stimulus{Kind: "job.result", Data: map[string]any{"jobId": "JOB-A", "outcome": "cancel"}}, "invalid-outcome"},
		{"non-string outcome", ossimulator.Stimulus{Kind: "job.result", Data: map[string]any{"jobId": "JOB-A", "outcome": 1}}, "malformed-result"},
		{"missing outcome", ossimulator.Stimulus{Kind: "job.result", Data: map[string]any{"jobId": "JOB-A"}}, "malformed-result"},
		{"malformed result", ossimulator.Stimulus{Kind: "job.result", Data: map[string]any{"jobId": "", "outcome": "failure"}}, "malformed-result"},
	} {
		t.Run(test.name, func(t *testing.T) {
			if err := machine.Inject(test.stimulus); err != nil {
				t.Fatal(err)
			}
			events, err := machine.Step()
			if err != nil {
				t.Fatal(err)
			}
			assertJSONEqual(t, machine.State(), before)
			if len(events) != 1 || events[0].Kind != "job.result.rejected" || events[0].Data["reason"] != test.reason {
				t.Fatalf("events = %#v, want reason %q", events, test.reason)
			}
		})
	}
}

func TestOutputTranslationOccursOnlyAfterAllComputeResults(t *testing.T) {
	machine := mustMachine(t)
	stimuli := []ossimulator.Stimulus{
		{Kind: "batch.submit", Data: validBatch()},
		{Kind: "clock.tick", Data: map[string]any{}},
		{Kind: "job.result", Data: map[string]any{"jobId": "JOB-A", "outcome": "failure"}},
		{Kind: "job.result", Data: map[string]any{"jobId": "JOB-B", "outcome": "success"}},
	}
	for i, stimulus := range stimuli {
		if err := machine.Inject(stimulus); err != nil {
			t.Fatal(err)
		}
		if _, err := machine.Step(); err != nil {
			t.Fatal(err)
		}
		state := machine.State().(map[string]any)
		if len(state["decimalRecords"].([]any)) != 0 {
			t.Fatalf("step %d emitted decimal output early: %#v", i+1, state["decimalRecords"])
		}
	}
	if machine.State().(map[string]any)["phase"] != "output-translation" {
		t.Fatalf("after compute phase = %#v", machine.State())
	}
	if err := machine.Inject(ossimulator.Stimulus{Kind: "clock.tick", Data: map[string]any{}}); err != nil {
		t.Fatal(err)
	}
	if events, err := machine.Step(); err != nil || len(events) != 1 || events[0].Kind != "batch.output-translated" {
		t.Fatalf("output step = %#v, %v", events, err)
	}
	state := machine.State().(map[string]any)
	if state["phase"] != "complete" || len(state["decimalRecords"].([]any)) != 2 {
		t.Fatalf("output state = %#v", state)
	}
}

func TestRejectionStateIsDetachedFromCaller(t *testing.T) {
	profile := Profile{}
	state := profile.InitialState().(map[string]any)
	input := ossimulator.Stimulus{Kind: "batch.submit", Data: map[string]any{"wrong": true}}
	next, effects, err := profile.Transition(state, 1, input)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(state, next) || len(effects) != 1 {
		t.Fatalf("reject mutated profile input: state=%#v next=%#v effects=%#v", state, next, effects)
	}
}

func mustMachine(t *testing.T) *ossimulator.Machine {
	t.Helper()
	machine, err := ossimulator.NewMachine(Profile{})
	if err != nil {
		t.Fatal(err)
	}
	return machine
}

func validBatch() map[string]any {
	return batchWithJobs(job(true, "JOB-A"), job(true, "JOB-B"))
}

func batchWithJobs(jobs ...map[string]any) map[string]any {
	values := make([]any, len(jobs))
	for i := range jobs {
		values[i] = jobs[i]
	}
	return map[string]any{"batchId": "BATCH-01", "jobs": values}
}

func job(coreMap bool, id string) map[string]any {
	return jobWithItems(coreMap, id, []any{
		map[string]any{"kind": "accounting"}, map[string]any{"kind": "control"},
		map[string]any{"kind": "program"}, map[string]any{"kind": "data"},
	})
}

func jobWithItems(coreMap bool, id string, items []any) map[string]any {
	return map[string]any{
		"jobId": id, "accountingTag": "acct-" + id, "coreMapDeclared": coreMap, "deckItems": items,
	}
}

func assertJSONEqual(t *testing.T, got, want any) {
	t.Helper()
	gotBytes, err := json.Marshal(got)
	if err != nil {
		t.Fatal(err)
	}
	wantBytes, err := json.Marshal(want)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(gotBytes, wantBytes) {
		t.Fatalf("JSON mismatch\ngot:  %s\nwant: %s", gotBytes, wantBytes)
	}
}
