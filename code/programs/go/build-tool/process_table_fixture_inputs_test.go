package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestPythonProcessTableFixtureSelectsOnlyItsNativeConsumer(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/process-table", Language: "python"},
		{Name: "python/os-architecture-simulator", Language: "python"},
		{Name: "go/os-architecture-simulator", Language: "go"},
	}
	want := map[string]bool{"python/process-table": true}

	for _, input := range []string{processTableFixturePath, processTablePythonReplayPath} {
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(selected, want) {
			t.Errorf("%s selected %v, err %v; want %v", input, selected, err, want)
		}
		selected, err = repositoryInputConsumersForChange([]string{input}, packages, "python")
		if err != nil || !reflect.DeepEqual(selected, want) {
			t.Errorf("Python-only %s selected %v, err %v; want %v", input, selected, err, want)
		}
		selected, err = repositoryInputConsumersForChange([]string{input}, packages, "go")
		if err != nil || len(selected) != 0 {
			t.Errorf("Go-only %s selected %v, err %v; want none", input, selected, err)
		}
	}

	for _, lookalike := range []string{
		processTableFixturePath + ".bak",
		"code/specs/fixtures/process-table-v1/README.md",
		"code/specs/fixtures/process-table-v1/schema.json",
		"code/specs/fixtures/process-table-v10/processes.json",
		`code\specs\fixtures\process-table-v1\processes.json`,
	} {
		if isPythonProcessTableFixtureInput(lookalike) {
			t.Errorf("predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}

	if got := repositoryInputsForPackage("python/process-table"); !reflect.DeepEqual(
		got, []string{processTableFixturePath, processTablePythonReplayPath},
	) {
		t.Fatalf("fallback hash inputs = %v", got)
	}
	exported := repositoryInputsByPackage()["python/process-table"]
	if exported == nil || !reflect.DeepEqual(
		exported.paths, []string{processTableFixturePath, processTablePythonReplayPath},
	) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln input export = %#v; want the two exact fixture files", exported)
	}
}

func TestPythonProcessTableFixtureInputsChangeFallbackHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "python", "process-table")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "__init__.py"), []byte("# package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("python/process-table")
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "python/process-table", Language: "python", Path: packageRoot}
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
	unread := filepath.Join(root, "code", "specs", "fixtures", "process-table-v1", "README.md")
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
