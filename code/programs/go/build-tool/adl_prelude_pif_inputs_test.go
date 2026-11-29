package main

import (
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func TestAdlPreludePifInputsSelectOnlyTheirConsumer(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/adl-prelude", Language: "rust"},
		{Name: "rust/pif-prelude", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
	}
	want := map[string]bool{"rust/adl-prelude": true}
	for _, input := range adlPreludePifPaths {
		if !isAdlPreludePifInput(input) {
			t.Fatalf("missing ADL PIF input: %s", input)
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, err %v", input, got, err)
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[1:], "all"); err == nil {
			t.Fatalf("%s without its consumer must fail closed", input)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "go"); err != nil || len(got) != 0 {
			t.Fatalf("language filtering for %s: got %v, err %v", input, got, err)
		}
	}
	for _, lookalike := range []string{
		"code/specs/data/pif/other.pif",
		"code/specs/data/pif/adl-core.pif.bak",
		"code/specs/data/pifx/adl-core.pif",
		"docs/code/specs/data/pif/adl-core.pif",
		`code\specs\data\pif\adl-core.pif`,
	} {
		if isAdlPreludePifInput(lookalike) {
			t.Errorf("lookalike accepted: %s", lookalike)
		}
		if got, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all"); err != nil || len(got) != 0 {
			t.Errorf("lookalike %s selected %v, err %v; want none", lookalike, got, err)
		}
	}
	if got := repositoryInputsForPackage("rust/adl-prelude"); !reflect.DeepEqual(got, adlPreludePifPaths) {
		t.Fatalf("fallback hash inputs = %v; want %v", got, adlPreludePifPaths)
	}
	exported := repositoryInputsByPackage()["rust/adl-prelude"]
	if exported == nil || !reflect.DeepEqual(exported.paths, adlPreludePifPaths) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln input export = %#v; want exactly the two PIF fixtures", exported)
	}
}
