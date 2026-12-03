package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestTlsP256FieldInputsSelectOnlyTheDedicatedRustPackage(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/tls-p256-field", Language: "rust"},
		{Name: "rust/tls-limb-arithmetic", Language: "rust"},
	}
	want := map[string]bool{"rust/tls-p256-field": true}
	inputs := []string{
		tlsP256FieldCasesPath,
		tlsP256FieldOraclePath,
		tlsP256FieldMulCasesPath,
		tlsP256FieldMulOraclePath,
		tlsP256FieldSquareInverseCasesPath,
		tlsP256FieldSquareInverseOraclePath,
	}
	for _, input := range inputs {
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
	if got := repositoryInputsForPackage("rust/tls-p256-field"); !reflect.DeepEqual(got, inputs) {
		t.Fatalf("fallback cache inputs %v, want %v", got, inputs)
	}
	exported := repositoryInputsByPackage()["rust/tls-p256-field"]
	if exported == nil || !reflect.DeepEqual(exported.paths, inputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln inputs = %#v; want only the exact F04b/F04e/F04h files", exported)
	}
	for _, lookalike := range []string{
		tlsP256FieldCasesPath + ".bak",
		"code/specs/data/tls-p256-field-add-sub/nested/cases.json",
		"code/specs/data/tls-p256-field-add-sub/README.md",
		tlsP256FieldMulCasesPath + ".bak",
		"code/specs/data/tls-p256-field-mul/nested/cases.json",
		"code/specs/data/tls-p256-field-mul/README.md",
		tlsP256FieldSquareInverseCasesPath + ".bak",
		"code/specs/data/tls-p256-field-square-inverse/nested/cases.json",
		"code/specs/data/tls-p256-field-square-inverse/README.md",
	} {
		got, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Fatalf("lookalike %s selected %v/%v", lookalike, got, err)
		}
	}
}

func TestTlsP256FieldInputsInvalidateOnlyTheirFallbackHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "tls-p256-field")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "Cargo.toml"), []byte("[package]\nname='tls-p256-field'\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("rust/tls-p256-field")
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/tls-p256-field", Language: "rust", Path: packageRoot}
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
			t.Errorf("change to %s did not invalidate the P-256 package cache identity", input)
		}
	}
}
