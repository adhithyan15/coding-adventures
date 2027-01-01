package cigates

import (
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"testing"
)

var unicode17RuntimeJobs = []string{"elixir", "lua", "perl", "haskell", "swift", "dart"}

// Source-derived inventory keeps the registry honest when the generator adds
// another output. Python joins adjacent string literals inside Path(...).
func unicode17GeneratorOutputs(t *testing.T) []string {
	t.Helper()
	path := filepath.Join("..", "..", "..", "..", "..", "scripts", "generate_tracked_artifact_unicode17.py")
	source, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	start := strings.Index(string(source), "LICENSE_TARGETS = (")
	end := strings.Index(string(source), "class _RejectRedirects")
	if start < 0 || end <= start {
		t.Fatal("generator output inventory moved; review the selector against the new source")
	}
	pathCall := regexp.MustCompile(`(?s)Path\(\s*((?:"[^"]*"\s*)+)\)`)
	quoted := regexp.MustCompile(`"[^"]*"`)
	outputs := make([]string, 0, 22)
	for _, call := range pathCall.FindAllStringSubmatch(string(source)[start:end], -1) {
		var path string
		for _, token := range quoted.FindAllString(call[1], -1) {
			part, err := strconv.Unquote(token)
			if err != nil {
				t.Fatal(err)
			}
			path += part
		}
		outputs = append(outputs, path)
	}
	if len(outputs) != 22 {
		t.Fatalf("generator output inventory has %d paths, want 22; review source and test", len(outputs))
	}
	return outputs
}

func assertUnicode17Jobs(t *testing.T, got map[string]bool, want bool, context string) {
	t.Helper()
	for _, runtime := range unicode17RuntimeJobs {
		id := "unicode17-" + runtime + "-conformance"
		if got[id] != want {
			t.Errorf("%s: %s = %t, want %t", context, id, got[id], want)
		}
	}
}

func TestUnicode17GateInputsFollowGeneratorOutputs(t *testing.T) {
	reg := loadRealRegistry(t)
	outputs := unicode17GeneratorOutputs(t)
	common := []string{
		"code/scripts/generate_tracked_artifact_unicode17.py",
		"code/scripts/tests/test_generate_tracked_artifact_unicode17.py",
		"code/specs/fixtures/build-tool-v1/UNICODE-LICENSE.txt",
	}
	for _, runtime := range unicode17RuntimeJobs {
		gate := reg.Gates["unicode17-"+runtime+"-conformance"]
		if len(gate.Packages) != 0 {
			t.Errorf("%s still selects affected build-tool packages: %v", runtime, gate.Packages)
		}
		want := make(map[string]bool, len(outputs)+len(common)+2)
		for _, path := range append(append([]string{}, outputs...), common...) {
			want[path] = true
		}
		if runtime == "lua" {
			want["code/scripts/setup_lua.py"] = true
			want["code/scripts/tests/test_setup_lua.py"] = true
		}
		seen := make(map[string]bool, len(gate.Paths))
		for _, path := range gate.Paths {
			if seen[path] || !want[path] {
				t.Errorf("%s has duplicate or unrelated input %s", runtime, path)
			}
			seen[path] = true
		}
		if len(seen) != len(want) {
			t.Errorf("%s has %d literal inputs, want %d", runtime, len(seen), len(want))
		}
	}
	for _, path := range outputs {
		for _, runtime := range unicode17RuntimeJobs {
			gate := reg.Gates["unicode17-"+runtime+"-conformance"]
			found := false
			for _, pattern := range gate.Paths {
				found = found || pattern == path
			}
			if !found {
				t.Errorf("%s lacks generated output %s", runtime, path)
			}
		}
		assertUnicode17Jobs(t, mustEvaluate(t, reg, map[string]bool{}, []string{path}, false), true, path)
	}
	for _, path := range common {
		assertUnicode17Jobs(t, mustEvaluate(t, reg, map[string]bool{}, []string{path}, false), true, path)
	}
}

func TestUnicode17GatesIgnoreOrdinaryBuildToolClosure(t *testing.T) {
	reg := loadRealRegistry(t)
	// The graph -> directed-graph -> Haskell build-tool closure is real.
	// It must remain BUILD-affected without becoming Unicode source input.
	affected := map[string]bool{
		"haskell/graph":               true,
		"haskell/directed-graph":      true,
		"haskell/programs/build-tool": true,
	}
	for _, path := range []string{
		"code/packages/haskell/graph/src/Graph.hs",
		"code/programs/haskell/build-tool/src/GraphDiffCore.hs",
		"code/programs/haskell/build-tool/src/TrackedArtifactUnicode17.hs.bak",
	} {
		assertUnicode17Jobs(t, mustEvaluate(t, reg, affected, []string{path}, false), false, path)
	}
	for _, path := range []string{"code/scripts/setup_lua.py", "code/scripts/tests/test_setup_lua.py"} {
		got := mustEvaluate(t, reg, affected, []string{path}, false)
		for _, runtime := range unicode17RuntimeJobs {
			want := runtime == "lua"
			id := "unicode17-" + runtime + "-conformance"
			if got[id] != want {
				t.Errorf("%s: %s = %t, want %t", path, id, got[id], want)
			}
		}
	}
}

func TestUnicode17GatesKeepBroadSafetyControls(t *testing.T) {
	reg := loadRealRegistry(t)
	for _, tc := range []struct {
		name     string
		affected map[string]bool
		files    []string
		force    bool
	}{
		{"force", map[string]bool{}, []string{}, true},
		{"missing affected", nil, []string{}, false},
		{"missing files", map[string]bool{}, nil, false},
		{"registry", map[string]bool{}, []string{DefaultRegistryPath}, false},
		{"workflow", map[string]bool{}, []string{CIWorkflowPath}, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			assertUnicode17Jobs(t, mustEvaluate(t, reg, tc.affected, tc.files, tc.force), true, tc.name)
		})
	}
	got, err := EvaluateWithImpact(reg, map[string]bool{}, nil, []string{}, false)
	if err != nil {
		t.Fatal(err)
	}
	assertUnicode17Jobs(t, got, true, "missing impact")
}

func TestUnicode17WorkflowUsesCheckedGeneratorBeforeRuntimeChecks(t *testing.T) {
	path := filepath.Join("..", "..", "..", "..", "..", "..", ".github", "workflows", "ci.yml")
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	workflow := string(data)
	jobHeading := regexp.MustCompile(`(?m)^  [a-z][a-z0-9-]+:$`)
	for _, runtime := range unicode17RuntimeJobs {
		heading := "  unicode17-" + runtime + "-conformance:"
		start := strings.Index(workflow, heading)
		if start < 0 {
			t.Errorf("workflow lacks %s", heading)
			continue
		}
		block := workflow[start+len(heading):]
		if next := jobHeading.FindStringIndex(block); next != nil {
			block = block[:next[0]]
		}
		for _, required := range []string{
			"code/scripts/generate_tracked_artifact_unicode17.py",
			"--check",
			"--self-check-runtime " + runtime,
		} {
			if !strings.Contains(block, required) {
				t.Errorf("%s no longer executes %q; review its selector", heading, required)
			}
		}
		if strings.Contains(block, "code/scripts/setup_lua.py") != (runtime == "lua") {
			t.Errorf("%s Lua setup source assumption changed", heading)
		}
	}
}
