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
	t.Parallel()

	packages := []discovery.Package{
		{Name: "rust/historical-web", Language: "rust"},
		{Name: "rust/twig-vm", Language: "rust"},
		{Name: "rust/historical-web-twig", Language: "rust"},
	}

	if selected, err := repositoryInputConsumersForChange([]string{historicalWebTwigHTTP09SourcePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/historical-web-twig": true}) {
		t.Fatalf("Twig source selection = %v, err %v; want dedicated Rust host only", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebTwigHTTP09SourcePath}, packages, "rust"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/historical-web-twig": true}) {
		t.Fatalf("Rust-only Twig source selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "rust"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/historical-web": true, "rust/historical-web-twig": true}) {
		t.Fatalf("Rust HWEB-00 vector selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebTwigHTTP09SourcePath}, packages[:2], "all"); err == nil {
		t.Fatal("missing rust/historical-web-twig consumer for Twig source must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages[:2], "rust"); err == nil {
		t.Fatal("missing rust/historical-web-twig consumer for HWEB-00 vectors must fail closed")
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
		if err != nil || selected["rust/historical-web-twig"] || selected["rust/twig-vm"] {
			t.Errorf("Twig lookalike or unrelated input %q selected %v, err %v", changed, selected, err)
		}
	}

	inputs := repositoryInputsForPackage("rust/historical-web-twig")
	wantInputs := []string{historicalWebTwigHTTP09SourcePath, historicalWebVectorsPath}
	if !reflect.DeepEqual(inputs, wantInputs) {
		t.Fatalf("Twig VM fallback inputs = %v, want %v", inputs, wantInputs)
	}
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "historical-web-twig")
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
	pkg := discovery.Package{Name: "rust/historical-web-twig", Language: "rust", Path: packageRoot}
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

	actualPackages, graph, triggers := repositoryTriggerSnapshotFor(t)
	hostTriggered := false
	for _, dependent := range triggers.Dependents("rust/twig-vm") {
		if dependent == "rust/historical-web-twig" {
			hostTriggered = true
			break
		}
	}
	if !hostTriggered {
		t.Fatal("legacy test-trigger graph is missing rust/twig-vm -> rust/historical-web-twig")
	}
	if affected := affectedForGraphWithTriggers(graph, triggers, map[string]bool{"rust/twig-vm": true}, nil, false); !affected["rust/historical-web-twig"] {
		t.Fatal("a changed Twig VM package does not affect the historical-web Twig test host")
	}
	checkout := toolchainFixtureRepoRoot(t)
	kiln, err := buildKilnLegacyGraph(actualPackages, checkout)
	if err != nil {
		t.Fatalf("build actual Kiln graph: %v", err)
	}
	foundHost := false
	for _, node := range kiln.Packages {
		if node.Name == "rust/historical-web-twig" {
			hasTwigVM := false
			for _, dep := range node.DevDeps {
				if dep == "rust/twig-vm" {
					hasTwigVM = true
					break
				}
			}
			if !hasTwigVM {
				t.Fatalf("actual Kiln Twig host dev dependencies = %v, want rust/twig-vm", node.DevDeps)
			}
			if !reflect.DeepEqual(node.RepoInputs, inputs) || len(node.RepoInputGlobs) != 0 || node.RepoInputsUnknown {
				t.Fatalf("actual Kiln Twig host repository inputs = %v, globs = %v, unknown = %v; want %v", node.RepoInputs, node.RepoInputGlobs, node.RepoInputsUnknown, inputs)
			}
			foundHost = true
		}
	}
	if !foundHost {
		t.Fatal("actual Kiln graph is missing rust/historical-web-twig")
	}
}
