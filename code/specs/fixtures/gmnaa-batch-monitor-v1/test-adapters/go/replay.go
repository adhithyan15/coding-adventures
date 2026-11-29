// Command replay checks the canonical HOS05 trace using the Go HOS03 Machine.
// It is outside the pure profile package because it reads fixture files.
package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"runtime"

	gmnaamonitor "github.com/adhithyan15/coding-adventures/code/packages/go/gmnaa-io-batch-monitor"
	ossimulator "github.com/adhithyan15/coding-adventures/code/packages/go/os-architecture-simulator"
)

const fixtureSHA256 = "8d4609502d28706f6476d9bfb3dc9942d55d7e57bfe9fd6dd67867f19e7f92b4"

type fixture struct {
	SchemaVersion int             `json:"schemaVersion"`
	Profile       string          `json:"profile"`
	Provenance    json.RawMessage `json:"provenance"`
	Cases         []fixtureCase   `json:"cases"`
}

type fixtureCase struct {
	ID               string        `json:"id"`
	InitialState     any           `json:"initialState"`
	Steps            []fixtureStep `json:"steps"`
	RestoreAfterStep int           `json:"restoreAfterStep"`
}

type fixtureStep struct {
	Stimulus        ossimulator.Stimulus     `json:"stimulus"`
	ExpectedState   any                      `json:"expectedState"`
	ExpectedEffects []ossimulator.TraceEvent `json:"expectedEffects"`
}

func main() {
	if err := verify(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	fmt.Println("HOS05 GM-NAA Go replay: 6 transitions, restored with 2 queued stimuli")
}

func verify() error {
	_, sourcePath, _, ok := runtime.Caller(0)
	if !ok {
		return fmt.Errorf("locate fixture replay source")
	}
	fixturePath := filepath.Join(filepath.Dir(sourcePath), "..", "..", "batches.json")
	encoded, err := os.ReadFile(fixturePath)
	if err != nil {
		return fmt.Errorf("read canonical HOS05 fixture: %w", err)
	}
	digest := fmt.Sprintf("%x", sha256.Sum256(encoded))
	if digest != fixtureSHA256 {
		return fmt.Errorf("HOS05 fixture SHA-256 = %s, want %s", digest, fixtureSHA256)
	}
	var data fixture
	decoder := json.NewDecoder(bytes.NewReader(encoded))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&data); err != nil {
		return fmt.Errorf("decode HOS05 fixture: %w", err)
	}
	if data.SchemaVersion != 1 || data.Profile != gmnaamonitor.ProfileID || len(data.Cases) != 1 {
		return fmt.Errorf("unexpected HOS05 fixture envelope")
	}
	return replayCase(data.Cases[0])
}

func replayCase(scenario fixtureCase) error {
	if scenario.ID != "failure-dump-continue" || len(scenario.Steps) != 6 || scenario.RestoreAfterStep != 4 {
		return fmt.Errorf("unexpected failure-dump-continue fixture shape")
	}
	profile := gmnaamonitor.Profile{}
	direct, err := ossimulator.NewMachine(profile)
	if err != nil {
		return err
	}
	assertJSONEqual("initial state", direct.State(), scenario.InitialState)

	// Enqueue the complete trace before step one. The checkpoint must preserve
	// its final two stimuli, which the restored machine consumes without replay.
	stimuli := make([]ossimulator.Stimulus, len(scenario.Steps))
	for i, step := range scenario.Steps {
		stimuli[i] = step.Stimulus
		if err := direct.Inject(step.Stimulus); err != nil {
			return fmt.Errorf("inject step %d: %w", i+1, err)
		}
	}

	var restored *ossimulator.Machine
	var restoredTrace []ossimulator.TraceEvent
	allExpected := make([]ossimulator.TraceEvent, 0, 10)
	for i, step := range scenario.Steps {
		directEvents, err := direct.Step()
		if err != nil {
			return fmt.Errorf("direct step %d: %w", i+1, err)
		}
		assertJSONEqual(fmt.Sprintf("step %d state", i+1), direct.State(), step.ExpectedState)
		assertJSONEqual(fmt.Sprintf("step %d effects", i+1), directEvents, step.ExpectedEffects)
		allExpected = append(allExpected, step.ExpectedEffects...)
		assertJSONEqual(fmt.Sprintf("trace through step %d", i+1), direct.Events(), allExpected)
		if direct.Tick() != uint64(i+1) {
			return fmt.Errorf("direct tick after step %d = %d", i+1, direct.Tick())
		}
		state, ok := direct.State().(map[string]any)
		if !ok {
			return fmt.Errorf("step %d state is not an object", i+1)
		}
		decimalRecords, ok := state["decimalRecords"].([]any)
		if !ok {
			return fmt.Errorf("step %d decimalRecords is not an array", i+1)
		}
		if i < 5 && len(decimalRecords) != 0 {
			return fmt.Errorf("output translation occurred before the final clock tick")
		}

		if i+1 == scenario.RestoreAfterStep {
			snapshot := direct.Snapshot()
			if len(snapshot.Pending) != 2 {
				return fmt.Errorf("checkpoint pending count = %d, want two", len(snapshot.Pending))
			}
			assertJSONEqual("checkpoint queued suffix", snapshot.Pending, stimuli[4:])
			encoded, err := direct.Serialize()
			if err != nil {
				return fmt.Errorf("serialize checkpoint: %w", err)
			}
			restored, err = ossimulator.Restore(profile, encoded)
			if err != nil {
				return fmt.Errorf("restore checkpoint: %w", err)
			}
			if !bytes.Equal(encoded, mustSerialize(restored)) {
				return fmt.Errorf("restored checkpoint serialization differs")
			}
			if restored.Tick() != 4 || len(restored.Snapshot().Pending) != 2 {
				return fmt.Errorf("restored checkpoint lost tick or pending suffix")
			}
			restoredTrace = make([]ossimulator.TraceEvent, 0, len(allExpected))
			restoredTrace = append(restoredTrace, allExpected...)
			assertJSONEqual("restored prefix state", restored.State(), step.ExpectedState)
		}

		if i+1 > scenario.RestoreAfterStep {
			continuedEvents, err := restored.Step()
			if err != nil {
				return fmt.Errorf("restored step %d: %w", i+1, err)
			}
			assertJSONEqual(fmt.Sprintf("restored step %d state", i+1), restored.State(), step.ExpectedState)
			assertJSONEqual(fmt.Sprintf("restored step %d effects", i+1), continuedEvents, step.ExpectedEffects)
			restoredTrace = append(restoredTrace, step.ExpectedEffects...)
			assertJSONEqual(fmt.Sprintf("restored trace through step %d", i+1), restored.Events(), restoredTrace)
			assertJSONEqual(fmt.Sprintf("direct/restored state after step %d", i+1), restored.State(), direct.State())
			assertJSONEqual(fmt.Sprintf("direct/restored effects after step %d", i+1), restored.Events(), direct.Events())
		}
	}
	if restored == nil || direct.Tick() != 6 || restored.Tick() != 6 {
		return fmt.Errorf("six-step run did not complete")
	}
	final, err := direct.Serialize()
	if err != nil {
		return err
	}
	if !bytes.Equal(final, mustSerialize(restored)) {
		return fmt.Errorf("direct and restored final snapshots differ")
	}
	return nil
}

func mustSerialize(machine *ossimulator.Machine) []byte {
	encoded, err := machine.Serialize()
	if err != nil {
		panic(err)
	}
	return encoded
}

func assertJSONEqual(label string, got, want any) {
	gotJSON, gotErr := json.Marshal(got)
	wantJSON, wantErr := json.Marshal(want)
	if gotErr != nil || wantErr != nil || !reflect.DeepEqual(gotJSON, wantJSON) {
		panic(fmt.Sprintf("%s mismatch: got %s (err %v), want %s (err %v)", label, gotJSON, gotErr, wantJSON, wantErr))
	}
}
