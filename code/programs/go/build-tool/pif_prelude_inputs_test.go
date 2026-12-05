package main

import (
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// PIF-INPUT-001 registers rust/pif-prelude's generator-drift test as a
// consumer of the committed fixture. Other packages may also consume it, so
// pin membership rather than requiring this to be the only selected package.
func TestPifPreludeFixtureSelectsGeneratorConsumer(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/pif-prelude", Language: "rust"},
		{Name: "rust/adl-prelude", Language: "rust"},
		{Name: "rust/pif-grammar", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "unknown/products", Language: "unknown"},
	}
	input := "code/specs/data/pif/prelude.pif"
	if !isPifPreludeInput(input) {
		t.Fatalf("missing committed PIF prelude input: %s", input)
	}
	got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
	if err != nil || !got["rust/pif-prelude"] {
		t.Fatalf("fixture selection = %v, err %v; want rust/pif-prelude", got, err)
	}
	if got, err := repositoryInputConsumersForChange([]string{input}, packages, "go"); err != nil || len(got) != 0 {
		t.Fatalf("Go-only selection = %v, err %v; want none", got, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{input}, packages[1:], "all"); err == nil {
		t.Fatal("missing pif-prelude consumer must fail closed even if another consumer exists")
	}

	for _, lookalike := range []string{
		input + ".bak",
		"code/specs/data/pif/other.pif",
		"code/specs/data/pifx/prelude.pif",
		"docs/code/specs/data/pif/prelude.pif",
		`code\specs\data\pif\prelude.pif`,
	} {
		if isPifPreludeInput(lookalike) {
			t.Errorf("lookalike matched: %s", lookalike)
		}
		if got, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all"); err != nil || len(got) != 0 {
			t.Errorf("lookalike %s selected %v, err %v; want none", lookalike, got, err)
		}
	}

	if got := repositoryInputsForPackage("rust/pif-prelude"); !reflect.DeepEqual(got, pifPreludePifPaths) {
		t.Fatalf("fallback hash inputs = %v; want %v", got, pifPreludePifPaths)
	}
	exported := repositoryInputsByPackage()["rust/pif-prelude"]
	if exported == nil || !reflect.DeepEqual(exported.paths, pifPreludePifPaths) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln input export = %#v; want exactly the committed PIF prelude", exported)
	}
}
