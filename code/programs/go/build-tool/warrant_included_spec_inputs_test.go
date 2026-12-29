package main

// Several Rust crates embed files from code/specs/ with include_str!. Such a
// file is not under the crate's directory and is no Cargo dependency edge, so
// an edit to it alone selects the crate only through a repositoryInputConsumers
// row. Without one, a broken fixture can merge green (issue #24117).

import (
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// everyRepositoryInputConsumerPackage stands in for discovery: a selected
// consumer that is not in the package list is an error.
func everyRepositoryInputConsumerPackage() []discovery.Package {
	var packages []discovery.Package
	for _, consumer := range repositoryInputConsumers {
		packages = append(packages, discovery.Package{Name: consumer.name, Language: consumer.language})
	}
	// Absent from the table until it gets a row; listed so that the test
	// fails on the selection, not on the package list.
	for _, name := range []string{
		"rust/cpu-lockstep", "rust/ingot4-isa", "rust/programs/vos-model-sat", "rust/twig-type-checker", "rust/warrant-machine",
	} {
		packages = append(packages, discovery.Package{Name: name, Language: "rust"})
	}
	return packages
}

func selectedForSpecEdit(t *testing.T, changed, language string) map[string]bool {
	t.Helper()
	got, err := repositoryInputConsumersForChange([]string{changed}, everyRepositoryInputConsumerPackage(), language)
	if err != nil {
		t.Fatalf("%s: %v", changed, err)
	}
	return got
}

func TestMachineCheckFixtureEditSelectsItsReaders(t *testing.T) {
	const dir = "code/specs/fixtures/warrant-profile-machine-check-v1/"

	// The one fixture warrant-machine embeds; warrant-grammar reads it too.
	got := selectedForSpecEdit(t, dir+"pos-refines-two-clock.warrant", "all")
	for _, name := range []string{"rust/warrant-grammar", "rust/warrant-machine"} {
		if !got[name] {
			t.Errorf("pos-refines-two-clock.warrant: %s not selected (got %v)", name, got)
		}
	}

	// warrant-grammar's corpus tests read every entry of the directory, the
	// README included. warrant-machine reads only the one fixture.
	for _, name := range []string{"README.md", "pos-machine-all-six-rows.warrant"} {
		got := selectedForSpecEdit(t, dir+name, "all")
		if !got["rust/warrant-grammar"] || got["rust/warrant-machine"] {
			t.Errorf("%s: want warrant-grammar and not warrant-machine, got %v", name, got)
		}
	}

	if got := selectedForSpecEdit(t, "code/specs/fixtures/warrant-profile-machine-check-v10/README.md", "all"); got["rust/warrant-grammar"] {
		t.Errorf("a lookalike directory selected %v", got)
	}
}

func TestIncludedSpecInputEditSelectsItsRustReader(t *testing.T) {
	cases := []struct {
		consumer string
		files    []string
	}{
		{"rust/cpu-lockstep", []string{
			"code/specs/data/ingot4/golden/G1.expect.json",
			"code/specs/data/ingot4/golden/G1.hex",
		}},
		{"rust/ingot4-isa", []string{
			"code/specs/data/ingot4/golden/U1.expect.json",
			"code/specs/data/ingot4/golden/U1.hex",
		}},
		{"rust/programs/vos-link", []string{"code/specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant"}},
		{"rust/programs/vos-model-sat", []string{"code/specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant"}},
		{"rust/test-bootstrap", []string{
			"code/specs/fixtures/fuzz-v1/cases.tfv",
			"code/specs/fixtures/pbt-v1/cases.tfv",
		}},
		{"rust/twig-type-checker", []string{
			"code/specs/twig-refinement-branch-consequence.warrant",
			"code/specs/twig-return-admission.warrant",
		}},
		{"rust/warrant-corpus-gen", []string{
			"code/specs/VER04r-warrant-corpus-v2.md",
			"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
			"code/specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant",
			"code/specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant",
			"code/specs/hash-functions.warrant",
			"code/specs/vos-sched-any.warrant",
			"code/specs/vos-sched-fp-bitmap.warrant",
			"code/specs/zeroize.warrant",
		}},
		{"rust/warrant-ir", []string{"code/specs/hash-functions.warrant"}},
	}
	for _, tc := range cases {
		for _, file := range tc.files {
			if got := selectedForSpecEdit(t, file, "all"); !got[tc.consumer] {
				t.Errorf("%s: %s not selected (got %v)", file, tc.consumer, got)
			}
			if got := selectedForSpecEdit(t, file, "python"); got[tc.consumer] {
				t.Errorf("%s: a python-only run selected %s", file, tc.consumer)
			}
			lookalike := strings.Replace(file, "code/specs/", "code/specs2/", 1)
			if got := selectedForSpecEdit(t, lookalike, "all"); got[tc.consumer] {
				t.Errorf("%s selected %s", lookalike, tc.consumer)
			}
		}
	}
}
