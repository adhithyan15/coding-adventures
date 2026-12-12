package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func TestElixirHistoricalWebVectorsSelectionAndKilnInputsAreExact(t *testing.T) {
	root := t.TempDir()
	webPath := filepath.Join(root, "code", "packages", "elixir", "historical_web")
	bootstrapPath := filepath.Join(root, "code", "packages", "elixir", "test_bootstrap")
	for _, path := range []string{webPath, bootstrapPath} {
		if err := os.MkdirAll(path, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	for path, contents := range map[string]string{
		filepath.Join(webPath, "BUILD"):         "# build-tool: deps = elixir/test_bootstrap\necho linux build\n",
		filepath.Join(webPath, "BUILD_windows"): "# build-tool: deps = elixir/test_bootstrap\necho windows build\n",
		filepath.Join(bootstrapPath, "BUILD"):   "echo bootstrap\n",
		filepath.Join(webPath, "mix.exs"):       "defmodule HistoricalWeb.MixProject do\nend\n",
		filepath.Join(bootstrapPath, "mix.exs"): "defmodule TestBootstrap.MixProject do\nend\n",
	} {
		if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	packages := []discovery.Package{
		{Name: "elixir/historical_web", Language: "elixir", Path: webPath},
		{Name: "elixir/test_bootstrap", Language: "elixir", Path: bootstrapPath},
	}
	for _, goos := range []string{"linux", "windows"} {
		projected := packagesForPlatform(packages, goos)
		wantBuild := "# build-tool: deps = elixir/test_bootstrap\necho linux build\n"
		if goos == "windows" {
			wantBuild = "# build-tool: deps = elixir/test_bootstrap\necho windows build\n"
		}
		if got := projected[0].BuildContent; got != wantBuild {
			t.Fatalf("%s Elixir BUILD projection = %q", goos, got)
		}
		selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, projected, "elixir")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"elixir/historical_web": true}) {
			t.Fatalf("%s Elixir HWEB00 selection = %v, err %v", goos, selected, err)
		}
		graph, err := buildKilnLegacyGraph(projected, root)
		if err != nil {
			t.Fatalf("build %s Kiln graph: %v", goos, err)
		}
		web := kilnPackageByName(t, graph, "elixir/historical_web")
		if !reflect.DeepEqual(web.RepoInputs, []string{historicalWebVectorsPath}) || len(web.RepoInputGlobs) != 0 || web.RepoInputsUnknown {
			t.Fatalf("%s Elixir Kiln inputs = %v, globs = %v, unknown = %v", goos, web.RepoInputs, web.RepoInputGlobs, web.RepoInputsUnknown)
		}
		if !reflect.DeepEqual(web.Deps[goos], []string{"elixir/test_bootstrap"}) {
			t.Fatalf("%s Elixir dependencies = %v; want test-bootstrap prerequisite", goos, web.Deps[goos])
		}
		bootstrap := kilnPackageByName(t, graph, "elixir/test_bootstrap")
		if elixirFixtureContains(bootstrap.RepoInputs, historicalWebVectorsPath) {
			t.Fatalf("%s Elixir test_bootstrap unexpectedly owns HWEB00 inputs: %v", goos, bootstrap.RepoInputs)
		}
	}
	if got := repositoryInputsForPackage("elixir/historical_web"); !reflect.DeepEqual(got, []string{historicalWebVectorsPath}) {
		t.Fatalf("Elixir fallback hash inputs = %v; want HWEB00 only", got)
	}
	for _, changed := range []string{historicalWebVectorsPath + ".bak", "code/specs/fixtures/historical-web-v2/vectors.json", historicalWebHTML2ParagraphsPath, historicalWebHTTP10RequestLinePath} {
		if isHistoricalWebVectors(changed) {
			t.Errorf("HWEB00 predicate accepted lookalike/additional input %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "elixir")
		if err != nil || len(selected) != 0 {
			t.Errorf("Elixir change %q selected %v, err %v; want no consumer", changed, selected, err)
		}
	}
}

func elixirFixtureContains(values []string, want string) bool {
	for _, value := range values {
		if value == want {
			return true
		}
	}
	return false
}
