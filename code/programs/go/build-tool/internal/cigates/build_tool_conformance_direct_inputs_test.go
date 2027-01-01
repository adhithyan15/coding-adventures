package cigates

import "testing"

func TestBuildToolConformanceUsesDirectInputsNotPackageClosure(t *testing.T) {
	reg := loadRealRegistry(t)
	const gate = "contracts-build-tool-conformance"
	if got := reg.Gates[gate].Packages; len(got) != 0 {
		t.Fatalf("shared Python contract gate has package closure %v", got)
	}

	for _, tc := range []struct {
		name, path string
		affected   map[string]bool
		want       bool
	}{
		{"OCaml graph with build-tool dependency", "code/packages/ocaml/graph/src/coding_adventures_graph.ml", map[string]bool{"ocaml/programs/build-tool": true}, false},
		{"Go build-tool source", "code/programs/go/build-tool/internal/resolver/resolver.go", map[string]bool{}, true},
		{"OCaml build-tool source", "code/programs/ocaml/build-tool/src/coding_adventures_build_tool.ml", map[string]bool{}, true},
		{"Go build-tool deleted source path", "code/programs/go/build-tool/internal/resolver/removed.go", map[string]bool{}, true},
		{"OCaml build-tool rename destination", "code/programs/ocaml/build-tool/lib/renamed.ml", map[string]bool{}, true},
		{"schema", "code/specs/schemas/build-plan-v1.schema.json", map[string]bool{}, true},
		{"fixture", "code/specs/fixtures/build-tool-v1/cases/graph-empty.json", map[string]bool{}, true},
		{"boundary module", "code/scripts/build_tool_boundary_sync.py", map[string]bool{}, true},
		{"authority module", "code/scripts/build_tool_conformance_authority.py", map[string]bool{}, true},
		{"Linux OCI module", "code/scripts/build_tool_conformance_linux_oci.py", map[string]bool{}, true},
		{"boundary test", "code/scripts/tests/test_build_tool_boundary_sync.py", map[string]bool{}, true},
		{"near path", "code/programs/ocaml/build-tooling/lib/build_tool.ml", map[string]bool{}, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := mustEvaluate(t, reg, tc.affected, []string{tc.path}, false)
			if got[gate] != tc.want {
				t.Fatalf("path %q selected shared contract = %t, want %t", tc.path, got[gate], tc.want)
			}
		})
	}

	for _, tc := range []struct {
		name  string
		paths []string
		force bool
	}{
		{"registry self-change", []string{RegistryPath}, false},
		{"workflow self-change", []string{CIWorkflowPath}, false},
		{"explicit force", []string{"code/packages/ocaml/graph/src/coding_adventures_graph.ml"}, true},
		{"unknown changed paths", nil, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := mustEvaluate(t, reg, map[string]bool{}, tc.paths, tc.force)
			if !got[gate] {
				t.Fatal("fail-open input skipped shared contract gate")
			}
		})
	}
}
