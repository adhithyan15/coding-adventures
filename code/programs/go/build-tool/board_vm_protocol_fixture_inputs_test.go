package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestBoardVMProtocolCorpusSelectsOnlyTheRustConsumer(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "go/build-tool", Language: "go"},
	}
	want := map[string]bool{"rust/board-vm-protocol": true}
	for _, input := range []string{boardVMProtocolVectorsPath, boardVMProtocolReferencePath} {
		for _, language := range []string{"all", "rust"} {
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(selected, want) {
				t.Errorf("%s (%s) selected %v, err %v; want %v", input, language, selected, err, want)
			}
		}
		for _, language := range []string{"go", "python", "typescript"} {
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || len(selected) != 0 {
				t.Errorf("%s (%s) selected %v, err %v; want none", input, language, selected, err)
			}
		}
	}

	for _, lookalike := range []string{
		boardVMProtocolVectorsPath + ".bak",
		"code/fixtures/board-vm/protocol/v10/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/README.md",
		"code/fixtures/board-vm/protocol/v1/nested/frames.tsv",
		`code\fixtures\board-vm\protocol\v1\frames.tsv`,
	} {
		if isBoardVMProtocolCorpusInput(lookalike) {
			t.Errorf("source-input predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMProtocolVectorsPath}, packages[1:], "all"); err == nil {
		t.Fatal("fixture-only change without its Rust consumer must fail closed")
	}

	wantInputs := []string{boardVMProtocolVectorsPath, boardVMProtocolReferencePath}
	if got := repositoryInputsForPackage("rust/board-vm-protocol"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("fallback hash inputs = %v; want %v", got, wantInputs)
	}
	exported := repositoryInputsByPackage()["rust/board-vm-protocol"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln input export = %#v; want exact fixture and oracle paths", exported)
	}
}

func TestBoardVMProtocolCorpusInputsChangeTheConsumerHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-protocol")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker.rs"), []byte("// package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("rust/board-vm-protocol")
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/board-vm-protocol", Language: "rust", Path: packageRoot}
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
			t.Errorf("editing declared source input %s did not change the Rust package hash", input)
		}
	}
}
