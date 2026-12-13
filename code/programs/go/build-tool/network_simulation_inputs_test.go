package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func networkSimulationPackages(root string) []discovery.Package {
	return []discovery.Package{{
		Name:     "python/network-stack",
		Language: "python",
		Path:     filepath.Join(root, filepath.FromSlash("code/packages/python/network-stack")),
	}}
}

func TestNetworkSimulationFixturesSelectOnlyPythonNetworkStack(t *testing.T) {
	packages := networkSimulationPackages(t.TempDir())
	for _, fixture := range networkSimulationFixturePaths {
		selected, err := repositoryInputConsumersForChange([]string{fixture}, packages, "all")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/network-stack": true}) {
			t.Errorf("all-language %s selection = %v, err %v; want only python/network-stack", fixture, selected, err)
		}
		selected, err = repositoryInputConsumersForChange([]string{fixture}, packages, "python")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/network-stack": true}) {
			t.Errorf("Python-only %s selection = %v, err %v; want python/network-stack", fixture, selected, err)
		}
		for _, language := range []string{"go", "rust", "typescript", "perl"} {
			selected, err = repositoryInputConsumersForChange([]string{fixture}, packages, language)
			if err != nil || len(selected) != 0 {
				t.Errorf("%s-only %s selection = %v, err %v; want no consumers", language, fixture, selected, err)
			}
		}
		if !isNetworkSimulationFixture(fixture) {
			t.Errorf("exact predicate rejected %s", fixture)
		}
	}

	negativeControls := []string{
		"code/specs/fixtures/network-simulation-v1/README.md",
		"code/specs/fixtures/network-simulation-v1/schema.json.bak",
		"code/specs/fixtures/network-simulation-v1/cases-extra.json",
		"code/specs/fixtures/network-simulation-v1/nested/invalid.json",
		"code/specs/fixtures/network-simulation-v10/cases.json",
		"code/specs/fixtures/network-simulation-v1ish/cases.json",
		"code/specs/fixtures/network-simulation-v1",
		`code\specs\fixtures\network-simulation-v1\cases.json`,
	}
	for _, changed := range negativeControls {
		if isNetworkSimulationFixture(changed) {
			t.Errorf("predicate accepted lookalike %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want no consumers", changed, selected, err)
		}
	}

	if _, err := repositoryInputConsumersForChange([]string{networkSimulationFixturePaths[0]}, nil, "all"); err == nil {
		t.Fatal("a matching fixture must fail closed when python/network-stack is missing")
	}
	inputs := repositoryInputsByPackage()["python/network-stack"]
	if inputs == nil || !reflect.DeepEqual(inputs.paths, networkSimulationFixturePaths) || len(inputs.globs) != 0 || inputs.unknown {
		t.Fatalf("exported selector inputs = %#v; want exact paths %v", inputs, networkSimulationFixturePaths)
	}
	if got := repositoryInputsForPackage("python/network-stack"); !reflect.DeepEqual(got, networkSimulationFixturePaths) {
		t.Fatalf("fallback hash inputs = %v; want exact paths %v", got, networkSimulationFixturePaths)
	}
}

func TestNetworkSimulationFixtureContentChangesPythonNetworkStackHash(t *testing.T) {
	root := t.TempDir()
	pkg := networkSimulationPackages(root)[0]
	localSource := filepath.Join(pkg.Path, "src", "network_stack", "network_wire.py")
	if err := os.MkdirAll(filepath.Dir(localSource), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(localSource, []byte("# stable source\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(pkg.Path, "BUILD"), []byte("echo network-stack\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, fixture := range networkSimulationFixturePaths {
		fullPath := filepath.Join(root, filepath.FromSlash(fixture))
		if err := os.MkdirAll(filepath.Dir(fullPath), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(fullPath, []byte("{\"version\":1}\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	hash := func() string {
		t.Helper()
		got, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
		if err != nil {
			t.Fatalf("hash Python network stack with registered fixtures: %v", err)
		}
		return got
	}
	for _, fixture := range networkSimulationFixturePaths {
		before := hash()
		fullPath := filepath.Join(root, filepath.FromSlash(fixture))
		if err := os.WriteFile(fullPath, []byte("{\"version\":2}\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		if after := hash(); before == after {
			t.Errorf("changing external fixture %s did not change the package hash", fixture)
		}
		if err := os.WriteFile(fullPath, []byte("{\"version\":1}\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
}
