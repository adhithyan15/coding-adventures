package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func TestLuaHistoricalWebVectorsSelectionAndKilnInputsAreExact(t *testing.T) {
	root := t.TempDir()
	webPath := filepath.Join(root, "code", "packages", "lua", "historical_web")
	bootstrapPath := filepath.Join(root, "code", "packages", "lua", "test_bootstrap")
	for _, path := range []string{webPath, bootstrapPath} {
		if err := os.MkdirAll(path, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	for path, contents := range map[string]string{
		filepath.Join(webPath, "BUILD"):                                                   "# build-tool: deps = lua/test_bootstrap\necho linux build\n",
		filepath.Join(webPath, "BUILD_windows"):                                           "# build-tool: deps = lua/test_bootstrap\necho windows build\n",
		filepath.Join(bootstrapPath, "BUILD"):                                             "echo bootstrap\n",
		filepath.Join(webPath, "coding-adventures-historical-web-0.1.0-1.rockspec"):       "package = \"coding-adventures-historical-web\"\ndependencies = { \"lua >= 5.4\" }\n",
		filepath.Join(bootstrapPath, "coding-adventures-test-bootstrap-0.1.0-1.rockspec"): "package = \"coding-adventures-test-bootstrap\"\ndependencies = { \"lua >= 5.4\" }\n",
	} {
		if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}

	packages := []discovery.Package{
		{Name: "lua/historical_web", Language: "lua", Path: webPath},
		{Name: "lua/test_bootstrap", Language: "lua", Path: bootstrapPath},
		{Name: "python/historical-web", Language: "python", Path: filepath.Join(root, "code", "packages", "python", "historical-web")},
	}
	for _, goos := range []string{"linux", "windows"} {
		projected := packagesForPlatform(packages, goos)
		wantBuild := "# build-tool: deps = lua/test_bootstrap\necho linux build\n"
		if goos == "windows" {
			wantBuild = "# build-tool: deps = lua/test_bootstrap\necho windows build\n"
		}
		if got := projected[0].BuildContent; got != wantBuild {
			t.Fatalf("%s Lua BUILD projection = %q", goos, got)
		}
		selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, projected, "lua")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"lua/historical_web": true}) {
			t.Fatalf("%s Lua HWEB00 selection = %v, err %v", goos, selected, err)
		}
		graph, err := buildKilnLegacyGraph(projected, root)
		if err != nil {
			t.Fatalf("build %s Kiln graph: %v", goos, err)
		}
		for _, name := range []string{"lua/historical_web", "lua/test_bootstrap"} {
			node := kilnPackageByName(t, graph, name)
			if name == "lua/historical_web" {
				if !reflect.DeepEqual(node.RepoInputs, []string{historicalWebVectorsPath}) || len(node.RepoInputGlobs) != 0 || node.RepoInputsUnknown {
					t.Fatalf("%s Lua Kiln inputs = %v, globs = %v, unknown = %v", goos, node.RepoInputs, node.RepoInputGlobs, node.RepoInputsUnknown)
				}
				if !reflect.DeepEqual(node.Deps[goos], []string{"lua/test_bootstrap"}) {
					t.Fatalf("%s Lua dependencies = %v; want lua/test_bootstrap prerequisite", goos, node.Deps[goos])
				}
			} else if luaContainsString(node.RepoInputs, historicalWebVectorsPath) {
				t.Fatalf("%s lua/test_bootstrap unexpectedly owns HWEB00 inputs: %v", goos, node.RepoInputs)
			}
		}
	}

	if got := repositoryInputsForPackage("lua/historical_web"); !reflect.DeepEqual(got, []string{historicalWebVectorsPath}) {
		t.Fatalf("Lua fallback hash inputs = %v; want HWEB00 only", got)
	}
	for _, changed := range []string{
		historicalWebVectorsPath + ".bak",
		"code/specs/fixtures/historical-web-v2/vectors.json",
		historicalWebHTML2ParagraphsPath,
		historicalWebHTTP10RequestLinePath,
	} {
		if isHistoricalWebVectors(changed) {
			t.Errorf("HWEB00 predicate accepted lookalike/additional input %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "lua")
		if err != nil || len(selected) != 0 {
			t.Errorf("Lua change %q selected %v, err %v; want no Lua consumer", changed, selected, err)
		}
	}
	for _, changed := range []string{historicalWebHTML2ParagraphsPath, historicalWebHTTP10RequestLinePath} {
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "python")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
			t.Errorf("Python-only historical web change %q selected %v, err %v", changed, selected, err)
		}
	}
}

func luaContainsString(values []string, want string) bool {
	for _, value := range values {
		if value == want {
			return true
		}
	}
	return false
}

func kilnPackageByName(t *testing.T, graph *kilnLegacyGraph, name string) kilnLegacyPackage {
	t.Helper()
	for _, node := range graph.Packages {
		if node.Name == name {
			return node
		}
	}
	t.Fatalf("Kiln graph missing %s", name)
	return kilnLegacyPackage{}
}
