package main

import (
	"path/filepath"
	"runtime"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

func TestScalarAffineSelectedBuildPreservesDeclaredDependencies(t *testing.T) {
	_, filename, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("cannot locate the build-tool test source")
	}
	repoRoot := filepath.Clean(filepath.Join(filepath.Dir(filename), "..", "..", "..", ".."))
	packages, err := discovery.DiscoverPackages(repoRoot)
	if err != nil {
		t.Fatal(err)
	}
	var scalarAffine discovery.Package
	for _, pkg := range packages {
		if pkg.Name == "python/programs/scalar-affine-vm-experiment" {
			scalarAffine = pkg
			break
		}
	}
	if scalarAffine.Name == "" {
		t.Fatal("discovery did not find the scalar-affine program")
	}

	dependencies := []string{
		"python/neural-graph-vm",
		"python/neural-network",
		"python/multi-directed-graph",
	}
	for _, platform := range []string{"linux", "windows"} {
		t.Run(platform, func(t *testing.T) {
			selected, err := overlayPlatformBuildFiles([]discovery.Package{scalarAffine}, platform, true)
			if err != nil {
				t.Fatal(err)
			}
			if len(selected) != 1 {
				t.Fatalf("selected package count = %d, want 1", len(selected))
			}

			// Keep manifest-derived dependencies out of this test so the edges
			// below prove that the resolver consumed the selected BUILD content.
			selected[0].Language = "unknown"
			graphPackages := append([]discovery.Package(nil), selected[0])
			for _, dependency := range dependencies {
				graphPackages = append(graphPackages, discovery.Package{
					Name:     dependency,
					Path:     filepath.Join(t.TempDir(), filepath.FromSlash(dependency)),
					Language: "unknown",
				})
			}
			graph, err := resolver.ResolveDependencies(graphPackages)
			if err != nil {
				t.Fatal(err)
			}
			for _, dependency := range dependencies {
				if !graph.HasEdge(dependency, selected[0].Name) {
					t.Errorf("%s selected BUILD content omitted dependency edge %s -> %s", platform, dependency, selected[0].Name)
				}
			}
		})
	}
}
