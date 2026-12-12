package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestJavaBoardVMProtocolInputsSelectAndHashJavaPackage(t *testing.T) {
	const packageName = "java/board-vm-protocol"
	inputs := []string{
		"code/specs/BVM12-java-board-vm-protocol-foundation.md",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
	}
	if got := repositoryInputsForPackage(packageName); !reflect.DeepEqual(got, inputs) {
		t.Fatalf("Java fallback hash inputs = %v; want %v", got, inputs)
	}
	exported := repositoryInputsByPackage()[packageName]
	if exported == nil || !reflect.DeepEqual(exported.paths, inputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Java Kiln input export = %#v; want the exact five source paths", exported)
	}

	root := t.TempDir()
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	packageRoot := filepath.Join(root, "code/packages/java/board-vm-protocol")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	marker := filepath.Join(packageRoot, "marker.java")
	if err := os.WriteFile(marker, []byte("class Marker {}\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: packageName, Language: "java", Path: packageRoot}
	selectedPackages := []discovery.Package{pkg}
	for _, input := range inputs {
		selected, err := repositoryInputConsumersForChange([]string{input}, selectedPackages, "java")
		wantSelected := map[string]bool{packageName: true}
		if err != nil || !reflect.DeepEqual(selected, wantSelected) {
			t.Fatalf("%s selected %v, err %v; want %v", input, selected, err, wantSelected)
		}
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
			t.Errorf("editing declared input %s did not change Java package hash", input)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, lookalike := range []string{
		inputs[0] + ".bak",
		inputs[2] + ".bak",
		inputs[3] + ".bak",
		inputs[4] + ".bak",
		"code/fixtures/board-vm/protocol/v10/frames.tsv",
	} {
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, selectedPackages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
		path := filepath.Join(root, filepath.FromSlash(lookalike))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("near miss\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("changed near miss\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before != after {
			t.Errorf("editing non-input lookalike %s changed Java package hash", lookalike)
		}
	}
	before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(marker, []byte("class Marker { int changed; }\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing Java package source did not change its own package hash")
	}
}
