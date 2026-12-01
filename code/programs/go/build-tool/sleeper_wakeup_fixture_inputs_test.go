package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestPythonSleeperWakeupFixtureRoutesOnlyItsNativeProfile(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/sleeper-wakeup-profile", Language: "python"},
		{Name: "python/process-table", Language: "python"},
		{Name: "python/virtual-deadline-queue", Language: "python"},
		{Name: "python/os-architecture-simulator", Language: "python"},
		{Name: "go/os-architecture-simulator", Language: "go"},
	}
	want := map[string]bool{"python/sleeper-wakeup-profile": true}
	inputs := []string{
		sleeperWakeupFixturePath,
		sleeperWakeupPythonReplayPath,
		sleeperWakeupPythonMachinePath,
	}

	for _, input := range inputs {
		for _, language := range []string{"all", "python"} {
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(selected, want) {
				t.Errorf("%s (%s) selected %v, err %v; want %v", input, language, selected, err, want)
			}
		}
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "go")
		if err != nil || len(selected) != 0 {
			t.Errorf("Go-only %s selected %v, err %v; want none", input, selected, err)
		}
	}

	for _, lookalike := range []string{
		sleeperWakeupFixturePath + ".bak",
		sleeperWakeupPythonMachinePath + ".bak",
		"code/specs/fixtures/sleeper-wakeup-v1/README.md",
		"code/specs/fixtures/sleeper-wakeup-v1/schema.json",
		"code/specs/fixtures/sleeper-wakeup-v10/cases.json",
		"code/specs/fixtures/sleeper-wakeup-v1/test-adapters/python",
		`code\specs\fixtures\sleeper-wakeup-v1\cases.json`,
	} {
		if isPythonSleeperWakeupFixtureInput(lookalike) {
			t.Errorf("predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}

	if got := repositoryInputsForPackage("python/sleeper-wakeup-profile"); !reflect.DeepEqual(got, inputs) {
		t.Fatalf("fallback hash inputs = %v, want %v", got, inputs)
	}
	exported := repositoryInputsByPackage()["python/sleeper-wakeup-profile"]
	if exported == nil || !reflect.DeepEqual(exported.paths, inputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln inputs = %#v; want only the three exact files", exported)
	}

	selected, err := repositoryInputConsumersForChange(
		[]string{sleeperWakeupFixturePath, "docs/renamed-sleeper-cases.json"}, packages, "all",
	)
	if err != nil || !reflect.DeepEqual(selected, want) {
		t.Errorf("fixture rename selected %v, err %v; want %v", selected, err, want)
	}
}

func TestPythonSleeperWakeupInputsChangeOnlyItsFallbackHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "python", "sleeper-wakeup-profile")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "pyproject.toml"), []byte("[project]\nname='sleeper-wakeup-profile'\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("python/sleeper-wakeup-profile")
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "python/sleeper-wakeup-profile", Language: "python", Path: packageRoot}
	before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, hashErr := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if hashErr != nil {
			t.Fatal(hashErr)
		}
		if before == after {
			t.Errorf("editing declared input %s did not change package hash", input)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}

	unread := filepath.Join(root, "code", "specs", "fixtures", "sleeper-wakeup-v1", "README.md")
	if err := os.MkdirAll(filepath.Dir(unread), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(unread, []byte("initial\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	before, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(unread, []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before != after {
		t.Fatal("editing unconsumed fixture README changed package hash")
	}
}
