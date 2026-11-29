package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func TestDartHistoricalWebVectorsSelectionAndKilnInputsAreExact(t *testing.T) {
	root := t.TempDir()
	webPath := filepath.Join(root, "code", "packages", "dart", "historical-web")
	pbtPath := filepath.Join(root, "code", "packages", "dart", "pbt")
	fuzzPath := filepath.Join(root, "code", "packages", "dart", "fuzz")
	for _, path := range []string{webPath, pbtPath, fuzzPath} {
		if err := os.MkdirAll(path, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	for path, content := range map[string]string{
		filepath.Join(webPath, "BUILD"):         "# build-tool: deps = dart/pbt,dart/fuzz\necho linux build\n",
		filepath.Join(webPath, "BUILD_windows"): "# build-tool: deps = dart/pbt,dart/fuzz\necho windows build\n",
		filepath.Join(webPath, "pubspec.yaml"):  "name: coding_adventures_historical_web\nversion: 0.1.0\n",
		filepath.Join(pbtPath, "BUILD"):         "echo pbt\n",
		filepath.Join(pbtPath, "pubspec.yaml"):  "name: coding_adventures_pbt\nversion: 0.1.0\n",
		filepath.Join(fuzzPath, "BUILD"):        "echo fuzz\n",
		filepath.Join(fuzzPath, "pubspec.yaml"): "name: coding_adventures_fuzz\nversion: 0.1.0\n",
	} {
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	packages := []discovery.Package{
		{Name: "dart/historical-web", Language: "dart", Path: webPath},
		{Name: "dart/pbt", Language: "dart", Path: pbtPath},
		{Name: "dart/fuzz", Language: "dart", Path: fuzzPath},
	}
	for _, goos := range []string{"linux", "windows"} {
		projected := packagesForPlatform(packages, goos)
		wantBuild := "# build-tool: deps = dart/pbt,dart/fuzz\necho linux build\n"
		if goos == "windows" {
			wantBuild = "# build-tool: deps = dart/pbt,dart/fuzz\necho windows build\n"
		}
		if got := projected[0].BuildContent; got != wantBuild {
			t.Fatalf("%s Dart BUILD projection = %q", goos, got)
		}
		selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, projected, "dart")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"dart/historical-web": true}) {
			t.Fatalf("%s Dart HWEB00 selection = %v, err %v", goos, selected, err)
		}
		graph, err := buildKilnLegacyGraph(projected, root)
		if err != nil {
			t.Fatalf("build %s Kiln graph: %v", goos, err)
		}
		web := kilnPackageByName(t, graph, "dart/historical-web")
		if !reflect.DeepEqual(web.RepoInputs, []string{historicalWebVectorsPath}) || len(web.RepoInputGlobs) != 0 || web.RepoInputsUnknown {
			t.Fatalf("%s Dart Kiln inputs = %v, globs = %v, unknown = %v", goos, web.RepoInputs, web.RepoInputGlobs, web.RepoInputsUnknown)
		}
		if !reflect.DeepEqual(web.Deps[goos], []string{"dart/fuzz", "dart/pbt"}) {
			t.Fatalf("%s Dart graph dependencies = %v; want the two test-only native packages", goos, web.Deps[goos])
		}
		pbt := kilnPackageByName(t, graph, "dart/pbt")
		if !reflect.DeepEqual(pbt.RepoInputs, []string{dartPbtV1CasesPath}) || len(pbt.RepoInputGlobs) != 0 || pbt.RepoInputsUnknown {
			t.Fatalf("%s Dart pbt Kiln inputs = %v, globs = %v, unknown = %v", goos, pbt.RepoInputs, pbt.RepoInputGlobs, pbt.RepoInputsUnknown)
		}
		fuzz := kilnPackageByName(t, graph, "dart/fuzz")
		if !reflect.DeepEqual(fuzz.RepoInputs, []string{dartFuzzV1CasesPath}) || len(fuzz.RepoInputGlobs) != 0 || fuzz.RepoInputsUnknown {
			t.Fatalf("%s Dart fuzz Kiln inputs = %v, globs = %v, unknown = %v", goos, fuzz.RepoInputs, fuzz.RepoInputGlobs, fuzz.RepoInputsUnknown)
		}
	}
	if got := repositoryInputsForPackage("dart/historical-web"); !reflect.DeepEqual(got, []string{historicalWebVectorsPath}) {
		t.Fatalf("Dart fallback hash inputs = %v; want HWEB00 only", got)
	}
	if got := repositoryInputsForPackage("dart/pbt"); !reflect.DeepEqual(got, []string{dartPbtV1CasesPath}) {
		t.Fatalf("Dart pbt fallback hash inputs = %v; want only its JSON cases", got)
	}
	if got := repositoryInputsForPackage("dart/fuzz"); !reflect.DeepEqual(got, []string{dartFuzzV1CasesPath}) {
		t.Fatalf("Dart fuzz fallback hash inputs = %v; want only its JSON cases", got)
	}
	if got, err := repositoryInputConsumersForChange([]string{dartPbtV1CasesPath}, packages, "dart"); err != nil || !reflect.DeepEqual(got, map[string]bool{"dart/pbt": true}) {
		t.Fatalf("Dart pbt JSON selection = %v, err %v", got, err)
	}
	if got, err := repositoryInputConsumersForChange([]string{dartFuzzV1CasesPath}, packages, "dart"); err != nil || !reflect.DeepEqual(got, map[string]bool{"dart/fuzz": true}) {
		t.Fatalf("Dart fuzz JSON selection = %v, err %v", got, err)
	}
	for _, changed := range []string{
		dartPbtV1CasesPath + ".bak",
		"code/specs/fixtures/pbt-v1/cases.tfv",
		"code/specs/fixtures/pbt-v10/cases.json",
		dartFuzzV1CasesPath + ".bak",
		"code/specs/fixtures/fuzz-v1/cases.tfv",
		"code/specs/fixtures/fuzz-v10/cases.json",
	} {
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "dart")
		if err != nil || len(selected) != 0 {
			t.Errorf("Dart corpus lookalike %q selected %v, err %v; want none", changed, selected, err)
		}
	}
	for _, changed := range []string{historicalWebVectorsPath + ".bak", "code/specs/fixtures/historical-web-v2/vectors.json", historicalWebHTML2ParagraphsPath, historicalWebHTTP10RequestLinePath} {
		if isHistoricalWebVectors(changed) {
			t.Errorf("HWEB00 predicate accepted lookalike/additional input %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "dart")
		if err != nil || len(selected) != 0 {
			t.Errorf("Dart change %q selected %v, err %v; want no consumer", changed, selected, err)
		}
	}
}
