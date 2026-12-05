package main

import (
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func TestAdlPreludePifInputsSelectRequiredConsumers(t *testing.T) {
	wantInputs := []string{
		"code/specs/data/pif/prelude.pif",
		"code/specs/data/pif/adl-core.pif",
		"code/specs/data/pif/adl-nat.pif",
		"code/specs/data/pif/adl-int.pif",
		"code/specs/data/pif/adl-int-additive.pif",
		"code/specs/data/pif/adl-int-multiplicative.pif",
		"code/specs/data/pif/adl-order.pif",
	}
	if !reflect.DeepEqual(adlPreludePifPaths, wantInputs) {
		t.Fatalf("ADL prelude external inputs = %v; want exactly %v", adlPreludePifPaths, wantInputs)
	}
	packages := []discovery.Package{
		{Name: "rust/adl-prelude", Language: "rust"},
		{Name: "rust/pif-prelude", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "unknown/products", Language: "unknown"},
	}
	for _, input := range adlPreludePifPaths {
		if !isAdlPreludePifInput(input) {
			t.Fatalf("missing ADL PIF input: %s", input)
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !got["rust/adl-prelude"] {
			t.Fatalf("%s: got %v, err %v; want ADL consumer", input, got, err)
		}
		// The products site also lists these data files as evidence (see
		// products_docs_input.go), so it is selected alongside the ADL consumer.
		if input != "code/specs/data/pif/prelude.pif" && !reflect.DeepEqual(got, withProductsConsumer(input, map[string]bool{"rust/adl-prelude": true})) {
			t.Fatalf("%s: got %v; want only ADL consumer", input, got)
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[2:], "all"); err == nil {
			t.Fatalf("%s without its consumer must fail closed", input)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "go"); err != nil || len(got) != 0 {
			t.Fatalf("language filtering for %s: got %v, err %v", input, got, err)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "rust"); err != nil || !got["rust/adl-prelude"] {
			t.Fatalf("Rust language filtering for %s: got %v, err %v", input, got, err)
		}
	}
	for _, lookalike := range []string{
		"code/specs/data/pif/other.pif",
		"code/specs/data/pif/adl-core.pif.bak",
		"code/specs/data/pif/adl-nat.pif.bak",
		"code/specs/data/pif/adl-int.pif.bak",
		"code/specs/data/pif/adl-int-additive.pif.bak",
		"code/specs/data/pif/adl-int-multiplicative.pif.bak",
		"code/specs/data/pif/adl-order.pif.bak",
		"code/specs/data/pif/adl-order.pif.copy",
		"code/specs/data/pifx/adl-core.pif",
		"docs/code/specs/data/pif/adl-core.pif",
		"docs-copy/code/specs/data/pif/adl-order.pif",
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
		t.Fatalf("Kiln input export = %#v; want exactly the seven PIF fixtures", exported)
	}
}
