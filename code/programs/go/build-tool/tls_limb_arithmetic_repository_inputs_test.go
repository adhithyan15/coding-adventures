package main

import (
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func TestTlsLimbArithmeticInputsSelectRustReplay(t *testing.T) {
	packages := []discovery.Package{{Name: "rust/tls-limb-arithmetic", Language: "rust"}}
	want := map[string]bool{"rust/tls-limb-arithmetic": true}
	for _, input := range []string{tlsLimbArithmeticCasesPath, tlsLimbArithmeticOraclePath, tlsLimbMultiplyCasesPath, tlsLimbMultiplyOraclePath} {
		for _, language := range []string{"all", "rust", "python"} {
			got, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			selected := map[string]bool{}
			if language == "all" || language == "rust" {
				selected = want
			}
			if err != nil || !reflect.DeepEqual(got, selected) {
				t.Fatalf("%s/%s got %v/%v, want %v", input, language, got, err, selected)
			}
		}
	}
	inputs := repositoryInputsForPackage("rust/tls-limb-arithmetic")
	if !reflect.DeepEqual(inputs, []string{tlsLimbArithmeticCasesPath, tlsLimbArithmeticOraclePath, tlsLimbMultiplyCasesPath, tlsLimbMultiplyOraclePath}) {
		t.Fatalf("fallback cache inputs %v", inputs)
	}
	for _, lookalike := range []string{
		tlsLimbArithmeticCasesPath + ".bak",
		"code/specs/data/tls-fixed-width-limb-arithmetic/nested/cases.json",
		tlsLimbMultiplyCasesPath + ".bak",
		"code/specs/data/tls-fixed-width-limb-multiply/nested/cases.json",
	} {
		got, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Fatalf("lookalike %s selected %v/%v", lookalike, got, err)
		}
	}
}
