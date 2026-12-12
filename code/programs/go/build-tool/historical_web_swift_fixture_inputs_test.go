package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestSwiftHistoricalWebVectorsSelectionAndKilnInputsAreExact(t *testing.T) {
	root := t.TempDir()
	webPath := filepath.Join(root, "code", "packages", "swift", "historical-web")
	bootstrapPath := filepath.Join(root, "code", "packages", "swift", "test-bootstrap")
	for _, path := range []string{webPath, bootstrapPath} {
		if err := os.MkdirAll(path, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	for path, contents := range map[string]string{
		filepath.Join(webPath, "BUILD"):               "# build-tool: deps=swift/test-bootstrap\necho Linux build\n",
		filepath.Join(webPath, "BUILD_windows"):       "# build-tool: deps=swift/test-bootstrap\necho Windows build\n",
		filepath.Join(bootstrapPath, "BUILD"):         "echo bootstrap\n",
		filepath.Join(webPath, "Package.swift"):       "// swift-tools-version: 6.0\nimport PackageDescription\nlet package = Package(name: \"historical-web\")\n",
		filepath.Join(bootstrapPath, "Package.swift"): "// swift-tools-version: 6.0\nimport PackageDescription\nlet package = Package(name: \"test-bootstrap\")\n",
	} {
		if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	packages := []discovery.Package{
		{Name: "swift/historical-web", Language: "swift", Path: webPath},
		{Name: "swift/test-bootstrap", Language: "swift", Path: bootstrapPath},
	}
	for _, goos := range []string{"linux", "windows"} {
		projected := packagesForPlatform(packages, goos)
		wantBuild := "# build-tool: deps=swift/test-bootstrap\necho Linux build\n"
		if goos == "windows" {
			wantBuild = "# build-tool: deps=swift/test-bootstrap\necho Windows build\n"
		}
		if got := projected[0].BuildContent; got != wantBuild {
			t.Fatalf("%s Swift BUILD projection = %q", goos, got)
		}
		selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, projected, "swift")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"swift/historical-web": true}) {
			t.Fatalf("%s Swift HWEB00 selection = %v, err %v", goos, selected, err)
		}
		graph, err := buildKilnLegacyGraph(projected, root)
		if err != nil {
			t.Fatalf("build %s Kiln graph: %v", goos, err)
		}
		web := kilnPackageByName(t, graph, "swift/historical-web")
		if !reflect.DeepEqual(web.RepoInputs, []string{historicalWebVectorsPath}) || len(web.RepoInputGlobs) != 0 || web.RepoInputsUnknown {
			t.Fatalf("%s Swift historical-web Kiln inputs = %v, globs = %v, unknown = %v", goos, web.RepoInputs, web.RepoInputGlobs, web.RepoInputsUnknown)
		}
		if !reflect.DeepEqual(web.Deps[goos], []string{"swift/test-bootstrap"}) {
			t.Fatalf("%s Swift dependencies = %v; want test-bootstrap prerequisite", goos, web.Deps[goos])
		}
		bootstrap := kilnPackageByName(t, graph, "swift/test-bootstrap")
		wantBootstrapInputs := []string{
			"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go",
			"code/scripts/bootstrap_harness_conformance.py",
			"code/scripts/fuzz_conformance.py",
			"code/scripts/pbt_conformance.py",
			"code/scripts/tfv.py",
			"code/specs/fixtures/fuzz-v1",
			"code/specs/fixtures/pbt-v1",
			"code/specs/fixtures/test-bootstrap-v1",
		}
		if !reflect.DeepEqual(bootstrap.RepoInputs, wantBootstrapInputs) || len(bootstrap.RepoInputGlobs) != 0 || bootstrap.RepoInputsUnknown {
			t.Fatalf("%s Swift test-bootstrap Kiln inputs = %v, globs = %v, unknown = %v; want %v", goos, bootstrap.RepoInputs, bootstrap.RepoInputGlobs, bootstrap.RepoInputsUnknown, wantBootstrapInputs)
		}
		if stringSliceContains(bootstrap.RepoInputs, historicalWebVectorsPath) {
			t.Fatalf("%s Swift test-bootstrap unexpectedly owns HWEB00 input %q", goos, historicalWebVectorsPath)
		}
		if selected, err := repositoryInputConsumersForChange([]string{pbtConformanceScriptPath}, projected, "swift"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"swift/test-bootstrap": true}) {
			t.Errorf("%s Swift PBT script selection = %v, err %v", goos, selected, err)
		}
		if selected, err := repositoryInputConsumersForChange([]string{fuzzConformanceScriptPath}, projected, "swift"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"swift/test-bootstrap": true}) {
			t.Errorf("%s Swift fuzz script selection = %v, err %v", goos, selected, err)
		}
		if selected, err := repositoryInputConsumersForChange([]string{goFuzzReferenceVectorPaths[0]}, projected, "swift"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"swift/test-bootstrap": true}) {
			t.Errorf("%s Swift Go fuzz reference-vector selection = %v, err %v", goos, selected, err)
		}
	}
	if got := repositoryInputsForPackage("swift/historical-web"); !reflect.DeepEqual(got, []string{historicalWebVectorsPath}) {
		t.Fatalf("Swift fallback hash inputs = %v; want HWEB00 only", got)
	}
	vectorPath := filepath.Join(root, filepath.FromSlash(historicalWebVectorsPath))
	if err := os.MkdirAll(filepath.Dir(vectorPath), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(vectorPath, []byte("initial\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "swift/historical-web", Language: "swift", Path: webPath}
	before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(vectorPath, []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(pkg.Name))
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing shared HWEB-00 vectors did not change the Swift package hash")
	}
	for _, changed := range []string{
		historicalWebVectorsPath + ".bak",
		"code/specs/fixtures/historical-web-v2/vectors.json",
		historicalWebHTML2ParagraphsPath,
		historicalWebHTTP10RequestLinePath,
		pbtConformanceScriptPath + ".bak",
		"code/scripts/tests/pbt_conformance.py",
		fuzzConformanceScriptPath + ".bak",
		"code/scripts/tests/fuzz_conformance.py",
		"code/packages/go/test-bootstrap/fuzz/mutate_test.go",
	} {
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "swift")
		if err != nil || len(selected) != 0 {
			t.Errorf("Swift unrelated/lookalike change %q selected %v, err %v; want no consumer", changed, selected, err)
		}
	}
}
