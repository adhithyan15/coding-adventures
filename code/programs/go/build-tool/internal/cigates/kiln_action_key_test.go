package cigates

import (
	"path/filepath"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

// The action-key implementation lives outside the Kiln program after KILN10.
// Exercise each selection input independently: direct paths must still select
// sandbox acceptance if package discovery is unavailable, while an affected
// package must select it without a changed file under that directory.
func TestKilnActionKeySelectsSandboxFromPathsAndAffectedPackage(t *testing.T) {
	reg := loadRealRegistry(t)
	for _, tc := range []struct {
		path       string
		sharedGate string
	}{
		{path: "code/packages/go/action-key/key.go"},
		{path: "code/packages/go/action-key/traced.go"},
		{path: "code/packages/go/action-key/go.mod"},
		{path: "code/packages/go/action-key/BUILD_windows", sharedGate: "build-windows-recipes"},
		{path: "code/packages/go/action-key/required_capabilities.json", sharedGate: "contracts-capability-cage"},
		{path: "code/packages/go/action-key/nested/removed.go"},
	} {
		t.Run(tc.path, func(t *testing.T) {
			got := mustEvaluate(t, reg, map[string]bool{}, []string{tc.path}, false)
			for id, selected := range got {
				if want := id == "kiln-sandbox" || id == tc.sharedGate; selected != want {
					t.Errorf("gate %q = %t, want %t for action-key path", id, selected, want)
				}
			}
		})
	}
	got := mustEvaluate(t, reg, map[string]bool{"go/action-key": true}, []string{}, false)
	if !got["kiln-sandbox"] {
		t.Fatal("affected action-key package omitted Kiln sandbox acceptance")
	}
}

// A directory prefix must not catch a sibling package or another language's
// action-key implementation. Package and path clauses are separate, so check
// both near misses rather than relying on one to mask the other.
func TestKilnActionKeySelectionDoesNotWidenToSiblings(t *testing.T) {
	reg := loadRealRegistry(t)
	for _, path := range []string{
		"code/packages/go/action-key-other/key.go",
		"code/packages/go/action-key.go",
		"code/packages/python/action-key/key.py",
		"code/packages/go/bitset/bitset.go",
		"README.md",
	} {
		t.Run(path, func(t *testing.T) {
			if mustEvaluate(t, reg, map[string]bool{}, []string{path}, false)["kiln-sandbox"] {
				t.Fatal("unrelated path selected Kiln sandbox acceptance")
			}
		})
	}
	for _, name := range []string{"go/action-key-other", "python/action-key", "go/bitset"} {
		if mustEvaluate(t, reg, map[string]bool{name: true}, []string{}, false)["kiln-sandbox"] {
			t.Errorf("unrelated affected package %q selected Kiln sandbox acceptance", name)
		}
	}
}

// Resolve the actual module metadata instead of teaching the selector another
// dependency rule. The ordinary prerequisite/dependent graph must carry the
// new brick into a Kiln build and carry a brick change back to Kiln acceptance.
func TestKilnActionKeyUsesExistingGoDependencyClosure(t *testing.T) {
	root, err := filepath.Abs("../../../../../..")
	if err != nil {
		t.Fatal(err)
	}
	var packages []discovery.Package
	for _, bucket := range []string{"packages", "programs"} {
		found, err := discovery.DiscoverPackages(filepath.Join(root, "code", bucket, "go"))
		if err != nil {
			t.Fatal(err)
		}
		packages = append(packages, found...)
	}
	graph, err := resolver.ResolveDependencies(packages)
	if err != nil {
		t.Fatal(err)
	}
	if !graph.HasEdge("go/action-key", "go/programs/kiln") {
		t.Fatal("Go module resolver omitted Kiln's action-key prerequisite")
	}
	if prerequisites, err := graph.Predecessors("go/action-key"); err != nil || len(prerequisites) != 0 {
		t.Fatalf("pure action-key module gained repository prerequisites: %v, %v", prerequisites, err)
	}
	affected := graph.AffectedNodes(map[string]bool{"go/action-key": true})
	if !affected["go/programs/kiln"] {
		t.Fatal("action-key change did not propagate to Kiln through the existing graph")
	}
	if !mustEvaluate(t, loadRealRegistry(t), affected, []string{}, false)["kiln-sandbox"] {
		t.Fatal("resolved affected closure omitted Kiln sandbox acceptance")
	}
}
