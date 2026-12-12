// Package main replays the shared HOS03f fixture through the native Go engine.
// File access is confined to this fixture-side command, not the package.
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"runtime"

	ossimulator "github.com/adhithyan15/coding-adventures/code/packages/go/os-architecture-simulator"
)

type fixture struct {
	SchemaVersion int           `json:"schemaVersion"`
	Cases         []fixtureCase `json:"cases"`
}

type fixtureCase struct {
	Profile         string                   `json:"profile"`
	Stimuli         []ossimulator.Stimulus   `json:"stimuli"`
	Budgets         []int                    `json:"budgets"`
	RestoreAfter    int                      `json:"restoreAfterBudget"`
	ExpectedTick    uint64                   `json:"expectedTick"`
	ExpectedState   any                      `json:"expectedState"`
	ExpectedEffects []ossimulator.TraceEvent `json:"expectedEffects"`
}

func main() {
	if err := verify(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	fmt.Println("Go HOS03f virtual I/O: 2 canonical cases and restore suffix passed")
}

func verify() error {
	_, sourcePath, _, ok := runtime.Caller(0)
	if !ok {
		return fmt.Errorf("locate Go virtual-I/O verifier")
	}
	encoded, err := os.ReadFile(filepath.Join(filepath.Dir(sourcePath), "..", "..", "cases.json"))
	if err != nil {
		return fmt.Errorf("read shared virtual-I/O fixture: %w", err)
	}
	var input fixture
	if err := json.Unmarshal(encoded, &input); err != nil {
		return fmt.Errorf("decode shared virtual-I/O fixture: %w", err)
	}
	if input.SchemaVersion != ossimulator.SchemaVersion || len(input.Cases) != 2 {
		return fmt.Errorf("expected schema %d and exactly two cases", ossimulator.SchemaVersion)
	}
	profiles := map[string]ossimulator.Profile{
		ossimulator.VirtualReadinessID:  ossimulator.VirtualReadinessProfile{},
		ossimulator.VirtualCompletionID: ossimulator.VirtualCompletionProfile{},
	}
	seen := make(map[string]bool, len(input.Cases))
	for _, scenario := range input.Cases {
		profile, ok := profiles[scenario.Profile]
		if !ok || seen[scenario.Profile] {
			return fmt.Errorf("unknown or duplicate profile %q", scenario.Profile)
		}
		seen[scenario.Profile] = true
		if err := replayCase(profile, scenario); err != nil {
			return fmt.Errorf("profile %s: %w", scenario.Profile, err)
		}
	}
	for id := range profiles {
		if !seen[id] {
			return fmt.Errorf("fixture is missing profile %q", id)
		}
	}
	return nil
}

func replayCase(profile ossimulator.Profile, scenario fixtureCase) error {
	if len(scenario.Stimuli) == 0 || len(scenario.Budgets) < 2 ||
		scenario.RestoreAfter < 1 || scenario.RestoreAfter >= len(scenario.Budgets) {
		return fmt.Errorf("case requires a bounded nonempty suffix restore split")
	}
	budgetTotal := 0
	for _, budget := range scenario.Budgets {
		if budget < 1 || budget > ossimulator.MaxRunBudget {
			return fmt.Errorf("invalid run budget %d", budget)
		}
		budgetTotal += budget
	}
	if budgetTotal != len(scenario.Stimuli) || uint64(budgetTotal) != scenario.ExpectedTick {
		return fmt.Errorf("budgets do not cover stimuli and expected tick")
	}
	machine, err := ossimulator.NewMachine(profile)
	if err != nil {
		return err
	}
	for _, stimulus := range scenario.Stimuli {
		if err := machine.Inject(stimulus); err != nil {
			return fmt.Errorf("inject %q: %w", stimulus.Kind, err)
		}
	}
	for _, budget := range scenario.Budgets[:scenario.RestoreAfter] {
		if _, err := machine.Run(budget); err != nil {
			return fmt.Errorf("prefix run: %w", err)
		}
	}
	checkpoint, err := machine.Serialize()
	if err != nil {
		return fmt.Errorf("serialize checkpoint: %w", err)
	}
	if len(machine.Snapshot().Pending) == 0 {
		return fmt.Errorf("restore checkpoint has no queued suffix")
	}
	restored, err := ossimulator.Restore(profile, checkpoint)
	if err != nil {
		return fmt.Errorf("restore checkpoint: %w", err)
	}
	for _, budget := range scenario.Budgets[scenario.RestoreAfter:] {
		if _, err := machine.Run(budget); err != nil {
			return fmt.Errorf("live continuation: %w", err)
		}
		if _, err := restored.Run(budget); err != nil {
			return fmt.Errorf("restored continuation: %w", err)
		}
	}
	if machine.Tick() != scenario.ExpectedTick {
		return fmt.Errorf("tick %d, want %d", machine.Tick(), scenario.ExpectedTick)
	}
	if err := equalJSON(machine.State(), scenario.ExpectedState); err != nil {
		return fmt.Errorf("final state: %w", err)
	}
	if err := equalJSON(machine.Events(), scenario.ExpectedEffects); err != nil {
		return fmt.Errorf("ordered effects: %w", err)
	}
	if err := equalJSON(restored.Events(), machine.Events()); err != nil {
		return fmt.Errorf("restored ordered effects: %w", err)
	}
	liveSnapshot, err := machine.Serialize()
	if err != nil {
		return err
	}
	restoredSnapshot, err := restored.Serialize()
	if err != nil {
		return err
	}
	if !bytes.Equal(liveSnapshot, restoredSnapshot) {
		return fmt.Errorf("restored continuation differs from live machine")
	}
	return nil
}

func equalJSON(actual, expected any) error {
	left, err := json.Marshal(actual)
	if err != nil {
		return err
	}
	right, err := json.Marshal(expected)
	if err != nil {
		return err
	}
	if !bytes.Equal(left, right) {
		return fmt.Errorf("JSON differs:\nactual: %s\nwant:   %s", left, right)
	}
	return nil
}
