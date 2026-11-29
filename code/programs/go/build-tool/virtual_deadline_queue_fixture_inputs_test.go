package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestPythonVirtualDeadlineQueueFixtureRoutesOnlyItsExactConsumer(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/virtual-deadline-queue", Language: "python"},
		{Name: "python/process-table", Language: "python"},
		{Name: "python/os-architecture-simulator", Language: "python"},
		{Name: "go/os-architecture-simulator", Language: "go"},
	}
	want := map[string]bool{"python/virtual-deadline-queue": true}
	inputs := []string{virtualDeadlineFixturePath, virtualDeadlinePythonReplayPath}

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
		virtualDeadlineFixturePath + ".bak",
		"code/specs/fixtures/virtual-deadline-queue-v2/README.md",
		"code/specs/fixtures/virtual-deadline-queue-v2/schema.json",
		"code/specs/fixtures/virtual-deadline-queue-v20/timers.json",
		"code/specs/fixtures/virtual-deadline-queue-v2/test-adapters/python",
		`code\specs\fixtures\virtual-deadline-queue-v2\timers.json`,
	} {
		if isPythonVirtualDeadlineQueueFixtureInput(lookalike) {
			t.Errorf("predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}

	if got := repositoryInputsForPackage("python/virtual-deadline-queue"); !reflect.DeepEqual(got, inputs) {
		t.Fatalf("fallback hash inputs = %v, want %v", got, inputs)
	}
	exported := repositoryInputsByPackage()["python/virtual-deadline-queue"]
	if exported == nil || !reflect.DeepEqual(exported.paths, inputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln inputs = %#v; want only the two exact files", exported)
	}

	selected, err := repositoryInputConsumersForChange(
		[]string{virtualDeadlineFixturePath, "docs/renamed-timers.json"}, packages, "all",
	)
	if err != nil || !reflect.DeepEqual(selected, want) {
		t.Errorf("fixture rename selected %v, err %v; want %v", selected, err, want)
	}
}

func TestPythonVirtualDeadlineQueueFixtureInputsChangeOnlyItsFallbackHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "python", "virtual-deadline-queue")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "pyproject.toml"), []byte("[project]\nname='virtual-deadline-queue'\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("python/virtual-deadline-queue")
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "python/virtual-deadline-queue", Language: "python", Path: packageRoot}
	for _, input := range inputs {
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before == after {
			t.Errorf("editing declared input %s did not change package hash", input)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}

	for _, unread := range []string{
		"code/specs/HOS04d-virtual-deadline-queue.md",
		"code/specs/fixtures/virtual-deadline-queue-v2/README.md",
	} {
		path := filepath.Join(root, filepath.FromSlash(unread))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before != after {
			t.Errorf("editing non-input %s changed package hash", unread)
		}
	}
}
