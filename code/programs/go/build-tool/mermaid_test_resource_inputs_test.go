package main

import (
	"os"
	"path/filepath"
	"runtime"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestMermaidTestResourcesChangePackageHashAndSelectTheirPackage(t *testing.T) {
	root := findRepoRoot("")
	cases := []struct {
		language    string
		packageName string
		fixtures    []string
	}{
		{
			language:    "typescript",
			packageName: "typescript/mermaid-diagram-image",
			fixtures: []string{
				"code/packages/typescript/mermaid-diagram-image/tests/fixtures/flowchart.mmd",
				"code/packages/typescript/mermaid-diagram-image/tests/fixtures/sequence.mmd",
				"code/packages/typescript/mermaid-diagram-image/tests/fixtures/state.mmd",
			},
		},
		{
			language:    "rust",
			packageName: "rust/mermaid-diagram-ir-json",
			fixtures: []string{
				"code/packages/rust/mermaid-diagram-ir-json/tests/golden/flow_bt.mmd",
				"code/packages/rust/mermaid-diagram-ir-json/tests/golden/flow_diamond_td.mmd",
				"code/packages/rust/mermaid-diagram-ir-json/tests/golden/flow_hostile_labels.mmd",
				"code/packages/rust/mermaid-diagram-ir-json/tests/golden/flow_rl.mmd",
				"code/packages/rust/mermaid-diagram-ir-json/tests/golden/flow_shapes_lr.mmd",
				"code/packages/rust/mermaid-diagram-ir-json/tests/golden/state_composite.mmd",
				"code/packages/rust/mermaid-diagram-ir-json/tests/golden/state_simple.mmd",
			},
		},
	}

	for _, tc := range cases {
		t.Run(tc.packageName, func(t *testing.T) {
			packages, err := discovery.DiscoverPackages(filepath.Join(root, "code", "packages", tc.language))
			if err != nil {
				t.Fatalf("discover %s packages: %v", tc.language, err)
			}
			var pkg discovery.Package
			found := false
			for _, candidate := range packages {
				if candidate.Name == tc.packageName {
					pkg, found = candidate, true
					break
				}
			}
			if !found {
				t.Fatalf("package %q was not discovered", tc.packageName)
			}

			for _, fixturePath := range tc.fixtures {
				t.Run(filepath.Base(fixturePath), func(t *testing.T) {
					absolute := filepath.Join(root, filepath.FromSlash(fixturePath))
					original, err := os.ReadFile(absolute)
					if err != nil {
						t.Fatalf("read fixture: %v", err)
					}
					info, err := os.Stat(absolute)
					if err != nil {
						t.Fatalf("stat fixture: %v", err)
					}
					restore := func() error { return os.WriteFile(absolute, original, info.Mode().Perm()) }
					t.Cleanup(func() {
						if err := restore(); err != nil {
							t.Errorf("restore exact fixture bytes: %v", err)
						}
					})

					before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
					if err != nil {
						t.Fatalf("hash package before fixture mutation: %v", err)
					}
					mutated := append([]byte(nil), original...)
					for i, b := range mutated {
						if b >= 'a' && b <= 'z' {
							mutated[i] = b - ('a' - 'A')
							break
						}
					}
					if string(mutated) == string(original) {
						t.Fatal("fixture has no ASCII letter for same-length mutation")
					}
					if err := os.WriteFile(absolute, mutated, info.Mode().Perm()); err != nil {
						t.Fatalf("write same-length fixture mutation: %v", err)
					}
					after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
					if err != nil {
						t.Fatalf("hash package after fixture mutation: %v", err)
					}
					if before == after {
						t.Fatal("same-length consumed Mermaid fixture mutation did not change the package hash")
					}
					if err := restore(); err != nil {
						t.Fatalf("restore fixture: %v", err)
					}
					restored, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
					if err != nil {
						t.Fatalf("hash package after exact fixture restore: %v", err)
					}
					if restored != before {
						t.Fatalf("restoring fixture did not restore hash: got %s, want %s", restored, before)
					}

					selected, err := changedPackageRootsForPlatform([]string{fixturePath}, packages, root, runtime.GOOS)
					if err != nil {
						t.Fatalf("select package for fixture-only path change: %v", err)
					}
					if len(selected) != 1 || !selected[tc.packageName] {
						t.Fatalf("fixture-only path selected %v, want only %s", selected, tc.packageName)
					}
				})
			}
		})
	}
}
