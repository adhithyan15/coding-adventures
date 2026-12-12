package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestHaskellHistoricalWebVectorsSelectionAndKilnInputsAreExact(t *testing.T) {
	root := t.TempDir()
	webPath := filepath.Join(root, "code", "packages", "haskell", "historical-web")
	bootstrapPath := filepath.Join(root, "code", "packages", "haskell", "test-bootstrap")
	for _, path := range []string{webPath, bootstrapPath} {
		if err := os.MkdirAll(path, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	for path, contents := range map[string]string{
		filepath.Join(webPath, "BUILD"):                      "# build-tool: deps = haskell/test-bootstrap\ncabal test all\n",
		filepath.Join(webPath, "BUILD_windows"):              "# build-tool: deps = haskell/test-bootstrap\ncabal test all\n",
		filepath.Join(bootstrapPath, "BUILD"):                "echo bootstrap\n",
		filepath.Join(webPath, "historical-web.cabal"):       "cabal-version: 3.0\nname: historical-web\n",
		filepath.Join(bootstrapPath, "test-bootstrap.cabal"): "cabal-version: 3.0\nname: test-bootstrap\n",
	} {
		if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	packages := []discovery.Package{
		{Name: "haskell/historical-web", Language: "haskell", Path: webPath},
		{Name: "haskell/test-bootstrap", Language: "haskell", Path: bootstrapPath},
	}
	for _, goos := range []string{"linux", "windows"} {
		projected := packagesForPlatform(packages, goos)
		wantBuild := "# build-tool: deps = haskell/test-bootstrap\ncabal test all\n"
		if got := projected[0].BuildContent; got != wantBuild {
			t.Fatalf("%s Haskell BUILD projection = %q", goos, got)
		}
		selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, projected, "haskell")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"haskell/historical-web": true}) {
			t.Fatalf("%s Haskell HWEB00 selection = %v, err %v", goos, selected, err)
		}
		graph, err := buildKilnLegacyGraph(projected, root)
		if err != nil {
			t.Fatalf("build %s Kiln graph: %v", goos, err)
		}
		web := kilnPackageByName(t, graph, "haskell/historical-web")
		if !reflect.DeepEqual(web.RepoInputs, []string{historicalWebVectorsPath}) || len(web.RepoInputGlobs) != 0 || web.RepoInputsUnknown {
			t.Fatalf("%s Haskell Kiln inputs = %v, globs = %v, unknown = %v", goos, web.RepoInputs, web.RepoInputGlobs, web.RepoInputsUnknown)
		}
		if !reflect.DeepEqual(web.Deps[goos], []string{"haskell/test-bootstrap"}) {
			t.Fatalf("%s Haskell dependencies = %v; want test-bootstrap prerequisite", goos, web.Deps[goos])
		}
		bootstrap := kilnPackageByName(t, graph, "haskell/test-bootstrap")
		if stringSliceContains(bootstrap.RepoInputs, historicalWebVectorsPath) {
			t.Fatalf("%s Haskell test-bootstrap unexpectedly owns HWEB00 inputs: %v", goos, bootstrap.RepoInputs)
		}
		wantBootstrapInputs := []string{
			"code/scripts/bootstrap_harness_conformance.py",
			"code/scripts/tfv.py",
			"code/specs/fixtures/pbt-v1",
			"code/specs/fixtures/test-bootstrap-v1",
		}
		if !reflect.DeepEqual(bootstrap.RepoInputs, wantBootstrapInputs) || len(bootstrap.RepoInputGlobs) != 0 || bootstrap.RepoInputsUnknown {
			t.Fatalf("%s Haskell test-bootstrap Kiln inputs = %v, globs = %v, unknown = %v; want %v", goos, bootstrap.RepoInputs, bootstrap.RepoInputGlobs, bootstrap.RepoInputsUnknown, wantBootstrapInputs)
		}
	}
	if got := repositoryInputsForPackage("haskell/historical-web"); !reflect.DeepEqual(got, []string{historicalWebVectorsPath}) {
		t.Fatalf("Haskell fallback hash inputs = %v; want HWEB00 only", got)
	}
	packageRoot := filepath.Join(root, "code", "packages", "haskell", "historical-web")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	vectorPath := filepath.Join(root, filepath.FromSlash(historicalWebVectorsPath))
	if err := os.MkdirAll(filepath.Dir(vectorPath), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(vectorPath, []byte("initial\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("haskell/historical-web")
	pkg := discovery.Package{Name: "haskell/historical-web", Language: "haskell", Path: packageRoot}
	before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(vectorPath, []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing shared HWEB-00 vectors did not change the Haskell package hash")
	}
	corpusSelected, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.json"}, packages, "haskell")
	if err != nil || !reflect.DeepEqual(corpusSelected, map[string]bool{"haskell/test-bootstrap": true}) {
		t.Fatalf("pbt-v1 corpus selection = %v, err %v; want test-bootstrap only", corpusSelected, err)
	}
	for _, changed := range []string{historicalWebVectorsPath + ".bak", "code/specs/fixtures/historical-web-v2/vectors.json", historicalWebHTML2ParagraphsPath, historicalWebHTTP10RequestLinePath} {
		if isHistoricalWebVectors(changed) {
			t.Errorf("HWEB00 predicate accepted lookalike/additional input %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "haskell")
		if err != nil || len(selected) != 0 {
			t.Errorf("Haskell change %q selected %v, err %v; want no consumer", changed, selected, err)
		}
	}
}

func stringSliceContains(values []string, want string) bool {
	for _, value := range values {
		if value == want {
			return true
		}
	}
	return false
}
