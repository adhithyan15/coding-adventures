package main

import (
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func FuzzNetworkSimulationFixtureSelector(f *testing.F) {
	for _, seed := range []string{
		"code/specs/fixtures/network-simulation-v1/schema.json",
		"code/specs/fixtures/network-simulation-v1/cases.json",
		"code/specs/fixtures/network-simulation-v1/invalid.json",
		"code/specs/fixtures/network-simulation-v1/README.md",
		"code/specs/fixtures/network-simulation-v1/cases.json.bak",
		"code/specs/fixtures/network-simulation-v10/cases.json",
		"code/specs/fixtures/network-simulation-v1ish/cases.json",
		`code\specs\fixtures\network-simulation-v1\cases.json`,
		"code/specs/fixtures/network-simulation-v1/nested/cases.json",
		"docs/network-simulation-v1/cases.json",
		"code/specs/fixtures/network-simulation-v1/é.json",
	} {
		f.Add(seed)
	}

	f.Fuzz(func(t *testing.T, changed string) {
		exact := false
		for _, fixture := range networkSimulationFixturePaths {
			if changed == fixture {
				exact = true
				break
			}
		}
		if got := isNetworkSimulationFixture(changed); got != exact {
			t.Fatalf("fixture predicate(%q) = %t, want exact-match result %t", changed, got, exact)
		}

		packages := []discovery.Package{{Name: "python/network-stack", Language: "python"}}
		for _, language := range []string{"all", "python", "go", "rust", "typescript", "perl"} {
			got, err := repositoryInputConsumersForChange([]string{changed}, packages, language)
			want := map[string]bool{}
			if exact && (language == "all" || language == "python") {
				want["python/network-stack"] = true
			}
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("selection for path %q and language %q = %v, err %v; want %v", changed, language, got, err, want)
			}
		}

		missing, err := repositoryInputConsumersForChange([]string{changed}, nil, "all")
		if exact && err == nil {
			t.Fatalf("canonical fixture %q did not fail closed for a missing reader (selected %v)", changed, missing)
		}
		if !exact && (err != nil || len(missing) != 0) {
			t.Fatalf("noncanonical path %q unexpectedly selected a missing reader: %v, err %v", changed, missing, err)
		}

		if got := repositoryInputsForPackage("python/network-stack"); !reflect.DeepEqual(got, networkSimulationFixturePaths) {
			t.Fatalf("fallback cache inputs = %v; want %v", got, networkSimulationFixturePaths)
		}
	})
}
