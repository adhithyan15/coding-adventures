package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestTwigHistoricalWebHTTP09SourceAndVectorsAreExactInputs(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/historical-web", Language: "rust"},
		{Name: "rust/twig-vm", Language: "rust"},
	}

	if selected, err := repositoryInputConsumersForChange([]string{historicalWebTwigHTTP09SourcePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/twig-vm": true}) {
		t.Fatalf("Twig source selection = %v, err %v; want rust/twig-vm only", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebTwigHTTP09SourcePath}, packages, "rust"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/twig-vm": true}) {
		t.Fatalf("Rust-only Twig source selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "rust"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/historical-web": true, "rust/twig-vm": true}) {
		t.Fatalf("Rust HWEB-00 vector selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebTwigHTTP09SourcePath}, packages[:1], "all"); err == nil {
		t.Fatal("missing rust/twig-vm consumer for Twig source must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages[:1], "rust"); err == nil {
		t.Fatal("missing rust/twig-vm consumer for HWEB-00 vectors must fail closed")
	}

	for _, changed := range []string{
		historicalWebTwigHTTP09SourcePath + ".bak",
		"code/packages/twig/historical-web/http09.tw/extra",
		"code/packages/twig/historical-web/http09-v2.tw",
		`code\packages\twig\historical-web\http09.tw`,
		historicalWebVectorsPath + ".bak",
		"code/specs/fixtures/historical-web-v2/vectors.json",
		"code/specs/fixtures/historical-web-v1/README.md",
		`code\specs\fixtures\historical-web-v1\vectors.json`,
		historicalWebHTML2ParagraphsPath,
		historicalWebHTTP10RequestLinePath,
		historicalWebHTTP10StatusLinePath,
	} {
		if isHistoricalWebTwigHTTP09Input(changed) {
			t.Errorf("Twig HWEB-00 predicate accepted lookalike or unrelated input %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "rust")
		if err != nil || selected["rust/twig-vm"] {
			t.Errorf("Twig lookalike or unrelated input %q selected %v, err %v", changed, selected, err)
		}
	}

	inputs := repositoryInputsForPackage("rust/twig-vm")
	wantInputs := []string{historicalWebTwigHTTP09SourcePath, historicalWebVectorsPath}
	if !reflect.DeepEqual(inputs, wantInputs) {
		t.Fatalf("Twig VM fallback inputs = %v, want %v", inputs, wantInputs)
	}
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "twig-vm")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker.rs"), []byte("// package marker\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	writeInput := func(path, contents string) string {
		t.Helper()
		fullPath := filepath.Join(root, filepath.FromSlash(path))
		if err := os.MkdirAll(filepath.Dir(fullPath), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(fullPath, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
		return fullPath
	}
	source := writeInput(historicalWebTwigHTTP09SourcePath, "; initial Twig source\n")
	vectors := writeInput(historicalWebVectorsPath, "initial HWEB-00 vectors\n")
	pkg := discovery.Package{Name: "rust/twig-vm", Language: "rust", Path: packageRoot}
	before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(source, []byte("; changed Twig source\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterSource, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == afterSource {
		t.Fatal("editing http09.tw did not change the Twig VM package hash")
	}
	if err := os.WriteFile(source, []byte("; initial Twig source\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	beforeVectors, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(vectors, []byte("changed HWEB-00 vectors\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterVectors, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeVectors == afterVectors {
		t.Fatal("editing HWEB-00 vectors.json did not change the Twig VM package hash")
	}
}
