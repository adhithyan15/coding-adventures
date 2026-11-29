package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestBoardVMProtocolCorpusSelectsRustAndTypeScriptConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "go/build-tool", Language: "go"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
	}
	want := map[string]bool{
		"rust/board-vm-protocol":     true,
		"typescript/board-vm-client": true,
	}
	for _, input := range []string{boardVMProtocolVectorsPath, boardVMProtocolReferencePath} {
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(selected, want) {
			t.Errorf("%s (all) selected %v, err %v; want %v", input, selected, err, want)
		}
		for language, expected := range map[string]map[string]bool{
			"go":         {},
			"python":     {},
			"rust":       {"rust/board-vm-protocol": true},
			"typescript": {"typescript/board-vm-client": true},
		} {
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(selected, expected) {
				t.Errorf("%s (%s) selected %v, err %v; want %v", input, language, selected, err, expected)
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
	if _, err := repositoryInputConsumersForChange([]string{boardVMProtocolVectorsPath}, packages[:3], "typescript"); err == nil {
		t.Fatal("TypeScript-filtered fixture change without its consumer must fail closed")
	}

	wantInputs := []string{boardVMProtocolVectorsPath, boardVMProtocolReferencePath}
	if got := repositoryInputsForPackage("rust/board-vm-protocol"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("fallback hash inputs = %v; want %v", got, wantInputs)
	}
	exported := repositoryInputsByPackage()["rust/board-vm-protocol"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln input export = %#v; want exact fixture and oracle paths", exported)
	}
	if got := repositoryInputsForPackage("typescript/board-vm-client"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("TypeScript fallback hash inputs = %v; want %v", got, wantInputs)
	}
	exported = repositoryInputsByPackage()["typescript/board-vm-client"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("TypeScript Kiln input export = %#v; want exact fixture and oracle paths", exported)
	}
}

func TestBoardVMProtocolCorpusInputsChangeBothConsumerHashes(t *testing.T) {
	root := t.TempDir()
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
	for _, consumer := range []struct {
		name, language, marker string
	}{
		{"rust/board-vm-protocol", "rust", "// package\n"},
		{"typescript/board-vm-client", "typescript", "// package\n"},
	} {
		packageRoot := filepath.Join(root, filepath.FromSlash("code/packages/"+consumer.name))
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "marker"), []byte(consumer.marker), 0o644); err != nil {
			t.Fatal(err)
		}
		pkg := discovery.Package{Name: consumer.name, Language: consumer.language, Path: packageRoot}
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
				t.Errorf("editing declared source input %s did not change the %s package hash", input, consumer.name)
			}
			if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
				t.Fatal(err)
			}
		}
	}
}
