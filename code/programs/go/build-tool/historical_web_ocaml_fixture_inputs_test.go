package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

func TestOCamlHistoricalWebVectorsSelectionAndKilnInputsAreExact(t *testing.T) {
	root := t.TempDir()
	webPath := filepath.Join(root, "code", "packages", "ocaml", "historical-web")
	bootstrapPath := filepath.Join(root, "code", "packages", "ocaml", "test-bootstrap")
	for _, path := range []string{webPath, bootstrapPath} {
		if err := os.MkdirAll(path, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	for path, contents := range map[string]string{
		filepath.Join(webPath, "BUILD"):              "# build-tool: deps = ocaml/test-bootstrap\nopam install . --deps-only --with-test -y\nopam exec -- dune runtest\n",
		filepath.Join(webPath, "BUILD_windows"):      "REM # build-tool: deps = ocaml/test-bootstrap\nopam install . --deps-only --with-test -y\nopam exec -- dune runtest\n",
		filepath.Join(bootstrapPath, "BUILD"):        "echo bootstrap\n",
		filepath.Join(webPath, "dune-project"):       "(lang dune 3.16)\n(name historical_web)\n",
		filepath.Join(bootstrapPath, "dune-project"): "(lang dune 3.16)\n(name test_bootstrap)\n",
	} {
		if err := os.WriteFile(path, []byte(contents), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	packages := []discovery.Package{
		{Name: "ocaml/historical-web", Language: "ocaml", Path: webPath},
		{Name: "ocaml/test-bootstrap", Language: "ocaml", Path: bootstrapPath},
	}
	for _, goos := range []string{"linux", "windows"} {
		projected := packagesForPlatform(packages, goos)
		wantBuild := "# build-tool: deps = ocaml/test-bootstrap\nopam install . --deps-only --with-test -y\nopam exec -- dune runtest\n"
		if goos == "windows" {
			wantBuild = "REM # build-tool: deps = ocaml/test-bootstrap\nopam install . --deps-only --with-test -y\nopam exec -- dune runtest\n"
		}
		if got := projected[0].BuildContent; got != wantBuild {
			t.Fatalf("%s OCaml BUILD projection = %q", goos, got)
		}
		selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, projected, "ocaml")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"ocaml/historical-web": true}) {
			t.Fatalf("%s OCaml HWEB00 selection = %v, err %v", goos, selected, err)
		}
		graph, err := buildKilnLegacyGraph(projected, root)
		if err != nil {
			t.Fatalf("build %s Kiln graph: %v", goos, err)
		}
		web := kilnPackageByName(t, graph, "ocaml/historical-web")
		if !reflect.DeepEqual(web.RepoInputs, []string{historicalWebVectorsPath}) || len(web.RepoInputGlobs) != 0 || web.RepoInputsUnknown {
			t.Fatalf("%s OCaml Kiln inputs = %v, globs = %v, unknown = %v", goos, web.RepoInputs, web.RepoInputGlobs, web.RepoInputsUnknown)
		}
		if !reflect.DeepEqual(web.Deps[goos], []string{"ocaml/test-bootstrap"}) {
			t.Fatalf("%s OCaml dependencies = %v; want test-bootstrap prerequisite", goos, web.Deps[goos])
		}
		bootstrap := kilnPackageByName(t, graph, "ocaml/test-bootstrap")
		if stringSliceContains(bootstrap.RepoInputs, historicalWebVectorsPath) {
			t.Fatalf("%s OCaml test-bootstrap unexpectedly owns HWEB00 inputs: %v", goos, bootstrap.RepoInputs)
		}
		wantBootstrapInputs := []string{
			"code/scripts/bootstrap_harness_conformance.py",
			"code/scripts/tfv.py",
			"code/specs/fixtures/pbt-v1",
			"code/specs/fixtures/test-bootstrap-v1",
		}
		if !reflect.DeepEqual(bootstrap.RepoInputs, wantBootstrapInputs) || len(bootstrap.RepoInputGlobs) != 0 || bootstrap.RepoInputsUnknown {
			t.Fatalf("%s OCaml test-bootstrap inputs = %v, globs = %v, unknown = %v; want %v", goos, bootstrap.RepoInputs, bootstrap.RepoInputGlobs, bootstrap.RepoInputsUnknown, wantBootstrapInputs)
		}

		resolved, err := resolver.ResolveDependencies(projected)
		if err != nil {
			t.Fatalf("resolve %s OCaml prerequisites: %v", goos, err)
		}
		plan := withRepositoryInputConsumers(resolved, map[string]bool{}, selected)
		if !reflect.DeepEqual(plan, map[string]bool{"ocaml/historical-web": true, "ocaml/test-bootstrap": true}) {
			t.Fatalf("%s HWEB00 plan = %v; want consumer and prerequisite only", goos, plan)
		}
		if !resolved.HasEdge("ocaml/test-bootstrap", "ocaml/historical-web") {
			t.Fatalf("%s OCaml test-bootstrap -> historical-web prerequisite edge missing", goos)
		}
	}

	if got := repositoryInputsForPackage("ocaml/historical-web"); !reflect.DeepEqual(got, []string{historicalWebVectorsPath}) {
		t.Fatalf("OCaml fallback hash inputs = %v; want HWEB00 only", got)
	}
	vectorPath := filepath.Join(root, filepath.FromSlash(historicalWebVectorsPath))
	if err := os.MkdirAll(filepath.Dir(vectorPath), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(vectorPath, []byte("initial\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "ocaml/historical-web", Language: "ocaml", Path: webPath}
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
		t.Fatal("editing shared HWEB-00 vectors did not change the OCaml package hash")
	}
	for _, changed := range []string{
		historicalWebVectorsPath + ".bak",
		"code/specs/fixtures/historical-web-v2/vectors.json",
		historicalWebHTML2ParagraphsPath,
		historicalWebHTTP10RequestLinePath,
		"code/packages/ocaml/historical-web/README.md",
		"code/packages/ocaml/test-bootstrap/test/corpus_data.ml",
	} {
		if isHistoricalWebVectors(changed) {
			t.Errorf("HWEB00 predicate accepted lookalike/additional input %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "ocaml")
		if err != nil || len(selected) != 0 {
			t.Errorf("OCaml change %q selected %v, err %v; want no consumer", changed, selected, err)
		}
	}
	corpusSelected, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.json"}, packages, "ocaml")
	if err != nil || !reflect.DeepEqual(corpusSelected, map[string]bool{"ocaml/test-bootstrap": true}) {
		t.Fatalf("pbt-v1 corpus selection = %v, err %v; want test-bootstrap only", corpusSelected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages[1:], "ocaml"); err == nil {
		t.Fatal("HWEB00 change with the OCaml historical-web consumer missing must fail closed")
	}
}
