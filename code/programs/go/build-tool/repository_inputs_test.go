package main

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"sort"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cigates"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

func TestIsMosaicRepositorySource(t *testing.T) {
	cases := []struct {
		path string
		want bool
	}{
		{"code/packages/mosaic/mosaic-pkg-toolkit/mosaic-package.toml", true},
		{"code/programs/mosaic/task-app/mosaic-package.toml", true},
		{"code/programs/mosaic/task-app/src/TaskApp.mll", true},
		{"code/packages/mosaic/mosaic-pkg-toolkit/src/Button.mil", true},
		{"code/packages/mosaic/mosaic-pkg-toolkit/src/Button.dark.msl", true},
		{"code/packages/rust/mosaic-emit-qt/fixtures/host-slider/src/Slider.mll", true},
		{"code/packages/rust/mosaic-app-conformance/package/mosaic-package.toml", true},
		// Not a guard input: other files in a Mosaic package, lookalike
		// names, paths outside code/, and non-Git (backslash) spellings.
		{"code/packages/mosaic/mosaic-pkg-toolkit/README.md", false},
		{"code/packages/mosaic/mosaic-pkg-toolkit/Cargo.toml", false},
		{"code/packages/mosaic/x/mosaic-package.toml.bak", false},
		{"code/packages/mosaic/x/old-mosaic-package.toml", false},
		{"code/packages/mosaic/x/src/Button.mill", false},
		{"code/packages/mosaic/x/src/.mil", false},
		{"docs/mosaic/Button.mil", false},
		{"mosaic-package.toml", false},
		{`code\packages\mosaic\x\Button.mil`, false},
	}
	for _, tc := range cases {
		if got := isMosaicRepositorySource(tc.path); got != tc.want {
			t.Errorf("isMosaicRepositorySource(%q) = %v, want %v", tc.path, got, tc.want)
		}
	}
}

func TestRngCorpusSelectsEveryFixedLane(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/rng", Language: "python"},
		{Name: "rust/rng", Language: "rust"},
		{Name: "go/rng", Language: "go"},
		{Name: "c/rng", Language: "c"},
		{Name: "cpp/rng", Language: "cpp"},
		{Name: "swift/rng", Language: "swift"},
		{Name: "typescript/rng", Language: "typescript"},
		{Name: "java/rng", Language: "java"},
		{Name: "kotlin/rng", Language: "kotlin"},
		{Name: "csharp/rng", Language: "csharp"},
		{Name: "fsharp/rng", Language: "fsharp"},
		{Name: "dart/rng", Language: "dart"},
		{Name: "ruby/rng", Language: "ruby"},
		{Name: "elixir/rng", Language: "elixir"},
		{Name: "lua/rng", Language: "lua"},
		{Name: "perl/rng", Language: "perl"},
		{Name: "haskell/rng", Language: "haskell"},
	}
	corpus := []string{"code/specs/fixtures/rng-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]bool{
		"python/rng": true, "rust/rng": true, "go/rng": true,
		"c/rng": true, "cpp/rng": true, "swift/rng": true,
		"typescript/rng": true, "java/rng": true, "kotlin/rng": true,
		"csharp/rng": true, "fsharp/rng": true, "dart/rng": true,
		"ruby/rng": true, "elixir/rng": true, "lua/rng": true,
		"perl/rng": true, "haskell/rng": true,
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	if got, _ := repositoryInputConsumersForChange(corpus, packages, "rust"); !reflect.DeepEqual(got, map[string]bool{"rust/rng": true}) {
		t.Fatalf("rust-only run selected %v", got)
	}
	for path, want := range map[string]bool{
		"code/specs/fixtures/rng-v1/cases.json":  true,
		"code/specs/fixtures/rng-v10/cases.json": false,
		"code/specs/fixtures/rng-v1":             false,
		"code/specs/rng.md":                      false,
	} {
		if isRngCorpus(path) != want {
			t.Errorf("isRngCorpus(%q) != %v", path, want)
		}
	}
	// The validator and its falsification tests run from python/rng's BUILD
	// (issue #21974), so each selects only python/rng; lookalikes select
	// nothing, and corpus lanes must not be selected by script edits.
	for _, path := range []string{
		"code/scripts/rng_conformance.py",
		"code/scripts/tests/test_rng_conformance.py",
	} {
		got, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"python/rng": true}) {
			t.Fatalf("%s selected %v, err %v, want only python/rng", path, got, err)
		}
		if isRngCorpus(path) {
			t.Errorf("isRngCorpus(%q) must stay corpus-only", path)
		}
	}
	for path, want := range map[string]bool{
		"code/specs/fixtures/rng-v1/cases.json":       true,
		"code/scripts/rng_conformance.py":             true,
		"code/scripts/tests/test_rng_conformance.py":  true,
		"code/scripts/rng_conformance.py.bak":         false,
		"code/scripts/tests/test_rng_conformance.pyc": false,
		"code/specs/fixtures/rng-v10/cases.json":      false,
		"code/specs/rng.md":                           false,
	} {
		if isRngInput(path) != want {
			t.Errorf("isRngInput(%q) != %v", path, want)
		}
	}
}

func TestPbtValidatorSelectsOnlyPythonTestBootstrap(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "rust/rng", Language: "rust"},
	}
	// The validator and its falsification tests run from
	// python/test-bootstrap's BUILD (issue #21974). The script itself is
	// also an exact-path input of swift/test-bootstrap, whose tests invoke
	// it; the test file selects only python/test-bootstrap. Corpus lanes
	// in other languages must not be selected by script edits.
	for path, want := range map[string]map[string]bool{
		"code/scripts/pbt_conformance.py":            {"python/test-bootstrap": true, "swift/test-bootstrap": true},
		"code/scripts/tests/test_pbt_conformance.py": {"python/test-bootstrap": true},
	} {
		got, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s selected %v, err %v, want %v", path, got, err, want)
		}
		if isPbtV1Corpus(path) {
			t.Errorf("isPbtV1Corpus(%q) must stay corpus-only", path)
		}
	}
	for path, want := range map[string]bool{
		"code/specs/fixtures/pbt-v1/cases.json":       true,
		"code/scripts/pbt_conformance.py":             true,
		"code/scripts/tests/test_pbt_conformance.py":  true,
		"code/scripts/tfv.py":                         true,
		"code/scripts/pbt_conformance.py.bak":         false,
		"code/scripts/tests/test_pbt_conformance.pyc": false,
		"code/specs/fixtures/pbt-v10/cases.json":      false,
		"code/scripts/fuzz_conformance.py":            false,
	} {
		if isPbtInput(path) != want {
			t.Errorf("isPbtInput(%q) != %v", path, want)
		}
	}
}

func TestMicrobenchmarkPairsFixtureSelectsThirtyNineConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/twig-guest-microbenchmark", Language: "rust"},
		{Name: "rust/wasm-guest-microbenchmark", Language: "rust"},
		{Name: "go/programs/benchmark-tool", Language: "go"},
		{Name: "dart/microbenchmark", Language: "dart"},
		{Name: "dart/rank-statistics", Language: "dart"},
		{Name: "elixir/microbenchmark", Language: "elixir"},
		{Name: "elixir/rank_statistics", Language: "elixir"},
		{Name: "lua/microbenchmark", Language: "lua"},
		{Name: "lua/rank_statistics", Language: "lua"},
		{Name: "perl/microbenchmark", Language: "perl"},
		{Name: "perl/rank-statistics", Language: "perl"},
		{Name: "haskell/microbenchmark", Language: "haskell"},
		{Name: "haskell/rank-statistics", Language: "haskell"},
		{Name: "ocaml/microbenchmark", Language: "ocaml"},
		{Name: "ocaml/rank-statistics", Language: "ocaml"},
		{Name: "csharp/microbenchmark", Language: "csharp"},
		{Name: "csharp/rank-statistics", Language: "csharp"},
		{Name: "fsharp/microbenchmark", Language: "fsharp"},
		{Name: "fsharp/rank-statistics", Language: "fsharp"},
		{Name: "java/microbenchmark", Language: "java"},
		{Name: "java/rank-statistics", Language: "java"},
		{Name: "kotlin/microbenchmark", Language: "kotlin"},
		{Name: "kotlin/rank-statistics", Language: "kotlin"},
		{Name: "c/microbenchmark", Language: "c"},
		{Name: "c/rank-statistics", Language: "c"},
		{Name: "swift/microbenchmark", Language: "swift"},
		{Name: "swift/rank-statistics", Language: "swift"},
		{Name: "cpp/microbenchmark", Language: "cpp"},
		{Name: "cpp/rank-statistics", Language: "cpp"},
		{Name: "ruby/microbenchmark", Language: "ruby"},
		{Name: "ruby/rank_statistics", Language: "ruby"},
		{Name: "rust/microbenchmark", Language: "rust"},
		{Name: "rust/rank-statistics", Language: "rust"},
		{Name: "typescript/microbenchmark", Language: "typescript"},
		{Name: "typescript/rank-statistics", Language: "typescript"},
		{Name: "go/microbenchmark", Language: "go"},
		{Name: "go/rank-statistics", Language: "go"},
		{Name: "python/microbenchmark", Language: "python"},
		{Name: "python/rank-statistics", Language: "python"},
	}
	fixture := []string{microbenchmarkPairsFixturePath}
	want := map[string]bool{"rust/twig-guest-microbenchmark": true, "rust/wasm-guest-microbenchmark": true, "go/programs/benchmark-tool": true, "csharp/microbenchmark": true, "csharp/rank-statistics": true, "fsharp/microbenchmark": true, "fsharp/rank-statistics": true, "java/microbenchmark": true, "java/rank-statistics": true, "kotlin/microbenchmark": true, "kotlin/rank-statistics": true, "c/microbenchmark": true, "c/rank-statistics": true, "swift/microbenchmark": true, "swift/rank-statistics": true, "cpp/microbenchmark": true, "cpp/rank-statistics": true, "ruby/microbenchmark": true, "ruby/rank_statistics": true, "rust/microbenchmark": true, "rust/rank-statistics": true, "typescript/microbenchmark": true, "typescript/rank-statistics": true, "go/microbenchmark": true, "go/rank-statistics": true, "python/microbenchmark": true, "python/rank-statistics": true, "dart/microbenchmark": true, "dart/rank-statistics": true, "elixir/microbenchmark": true, "elixir/rank_statistics": true, "lua/microbenchmark": true, "lua/rank_statistics": true, "perl/microbenchmark": true, "perl/rank-statistics": true, "haskell/microbenchmark": true, "haskell/rank-statistics": true, "ocaml/microbenchmark": true, "ocaml/rank-statistics": true}
	if got, err := repositoryInputConsumersForChange(fixture, packages, "all"); err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("all-language fixture selection got %v, err %v; want %v", got, err, want)
	}
	for language, expected := range map[string]map[string]bool{
		"csharp":     {"csharp/microbenchmark": true, "csharp/rank-statistics": true},
		"fsharp":     {"fsharp/microbenchmark": true, "fsharp/rank-statistics": true},
		"java":       {"java/microbenchmark": true, "java/rank-statistics": true},
		"kotlin":     {"kotlin/microbenchmark": true, "kotlin/rank-statistics": true},
		"c":          {"c/microbenchmark": true, "c/rank-statistics": true},
		"swift":      {"swift/microbenchmark": true, "swift/rank-statistics": true},
		"cpp":        {"cpp/microbenchmark": true, "cpp/rank-statistics": true},
		"ruby":       {"ruby/microbenchmark": true, "ruby/rank_statistics": true},
		"rust":       {"rust/twig-guest-microbenchmark": true, "rust/wasm-guest-microbenchmark": true, "rust/microbenchmark": true, "rust/rank-statistics": true},
		"typescript": {"typescript/microbenchmark": true, "typescript/rank-statistics": true},
		"haskell":    {"haskell/microbenchmark": true, "haskell/rank-statistics": true},
		"wasm":       {},
		"dart":       {"dart/microbenchmark": true, "dart/rank-statistics": true},
		"elixir":     {"elixir/microbenchmark": true, "elixir/rank_statistics": true},
		"lua":        {"lua/microbenchmark": true, "lua/rank_statistics": true},
		"perl":       {"perl/microbenchmark": true, "perl/rank-statistics": true},
		"ocaml":      {"ocaml/microbenchmark": true, "ocaml/rank-statistics": true},
		"go":         {"go/programs/benchmark-tool": true, "go/microbenchmark": true, "go/rank-statistics": true},
		"python":     {"python/microbenchmark": true, "python/rank-statistics": true},
	} {
		if got, err := repositoryInputConsumersForChange(fixture, packages, language); err != nil || !reflect.DeepEqual(got, expected) {
			t.Errorf("%s fixture selection got %v, err %v; want %v", language, got, err, expected)
		}
	}
	for path, matches := range map[string]bool{
		microbenchmarkPairsFixturePath:                     true,
		microbenchmarkPairsFixturePath + ".bak":            false,
		"code/specs/fixtures/microbenchmark-pairs-v2.json": false,
		"code/specs/fixtures/other.json":                   false,
		`code\specs\fixtures\microbenchmark-pairs-v1.json`: false,
	} {
		if got := isMicrobenchmarkPairsFixture(path); got != matches {
			t.Errorf("isMicrobenchmarkPairsFixture(%q) = %v, want %v", path, got, matches)
		}
	}
	// Every absent consumer must fail closed, including ports appended later.
	for index, missing := range packages {
		incomplete := append([]discovery.Package{}, packages[:index]...)
		incomplete = append(incomplete, packages[index+1:]...)
		if got, err := repositoryInputConsumersForChange(fixture, incomplete, "all"); err == nil || len(got) != 0 {
			t.Errorf("missing %s must fail closed: got %v, err %v", missing.Name, got, err)
		}
	}
}

func TestGameClockInputsSelectRustConsumerAndGlobalWarrantChecker(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/game-clock", Language: "rust"},
		{Name: "rust/fixed-point", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/warrant-ir", Language: "rust"},
		{Name: "typescript/game-clock", Language: "typescript"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "rust/wasm-leb128", Language: "rust"},
		// wasm-leb128 is a warrantAdopters row since its adopter PR (CV2 S10), so a change to its spec
		// selects the generator too, and a consumer missing from discovery is a hard error
		{Name: "rust/warrant-corpus-gen", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "go/warrant-corpus", Language: "go"},
		{Name: "go/build-tool", Language: "go"},
	}
	corpus := []string{"code/specs/fixtures/game-clock-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"rust/game-clock": true, "typescript/game-clock": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	if got, err := repositoryInputConsumersForChange(corpus, packages, "rust"); err != nil || !reflect.DeepEqual(got, map[string]bool{"rust/game-clock": true}) {
		t.Fatalf("rust-only selection got %v, err %v", got, err)
	}
	if got, err := repositoryInputConsumersForChange(corpus, packages, "typescript"); err != nil || !reflect.DeepEqual(got, map[string]bool{"typescript/game-clock": true}) {
		t.Fatalf("typescript-only selection got %v, err %v", got, err)
	}
	if got, err := repositoryInputConsumersForChange(corpus, packages, "go"); err != nil || len(got) != 0 {
		t.Fatalf("go-only selection got %v, err %v", got, err)
	}
	warrantPath := []string{"code/specs/game-clock.warrant"}
	if got, err := repositoryInputConsumersForChange(warrantPath, packages, "all"); err != nil || !reflect.DeepEqual(got, map[string]bool{"rust/game-clock": true, "rust/warrant-grammar": true}) {
		t.Fatalf("GAME10 Warrant selection got %v, err %v", got, err)
	}
	if got, err := repositoryInputConsumersForChange(warrantPath, packages, "typescript"); err != nil || len(got) != 0 {
		t.Fatalf("TypeScript must not be selected for the Warrant spec: got %v, err %v", got, err)
	}
	if got, err := repositoryInputConsumersForChange(warrantPath, packages, "rust"); err != nil || !reflect.DeepEqual(got, map[string]bool{"rust/game-clock": true, "rust/warrant-grammar": true}) {
		t.Fatalf("rust-only GAME10 Warrant selection got %v, err %v", got, err)
	}
	for _, input := range gameClockInputPaths {
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "rust")
		if err != nil || !selected["rust/game-clock"] {
			t.Fatalf("Rust-only input %s selected %v, err %v; want rust/game-clock", input, selected, err)
		}
	}
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/wasm-leb128.warrant"}, packages, "all"); err != nil || !reflect.DeepEqual(got, map[string]bool{"rust/wasm-leb128": true, "rust/warrant-grammar": true, "python/warrant-oracle": true, "rust/warrant-corpus-gen": true, "rust/ca-assurance-report": true}) {
		t.Fatalf("other Warrant consumers selection got %v, err %v", got, err)
	}
	for path, want := range map[string]bool{
		"code/specs/fixtures/game-clock-v1/cases.json":     true,
		"code/specs/fixtures/game-clock-v10/cases.json":    false,
		"code/specs/fixtures/game-clock-v1":                false,
		"code/specs/fixtures/game-clock-v1-old/cases.json": false,
		"code/specs/game-clock-v10.warrant":                false,
		"code/specs/game-clock.warrant.bak":                false,
		"code/specs/other-game-clock.warrant":              false,
	} {
		if got := isGameClockCorpusInput(path); got != want {
			t.Errorf("isGameClockCorpusInput(%q) = %v, want %v", path, got, want)
		}
	}
	for _, path := range gameClockInputPaths {
		if !isGameClockInput(path) {
			t.Errorf("Rust game-clock input %q was not selected", path)
		}
	}
	if !sort.StringsAreSorted(gameClockInputPaths) {
		t.Fatalf("Rust game-clock inputs are not sorted: %v", gameClockInputPaths)
	}
	for _, path := range []string{
		".cargo/config.toml.bak",
		"code/packages/rust/Cargo.toml.bak",
		"code/packages/rust/game-clock/../../Cargo.lock",
		"code/specs/fixtures/game-clock-v10/cases.json",
		"code/specs/game-clock.warrant.bak",
	} {
		if isGameClockInput(path) {
			t.Errorf("lookalike Rust game-clock path %q was selected", path)
		}
	}
	if !isGameClockInput("code/specs/game-clock.warrant") || isGameClockCorpusInput("code/specs/game-clock.warrant") {
		t.Fatal("the Warrant spec selects Rust only, not the TypeScript corpus consumer")
	}
}

func TestGameInputFrameV1SelectsRustAndTypeScriptConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/game-input-frame", Language: "rust"},
		{Name: "rust/game-clock", Language: "rust"},
		{Name: "rust/fixed-point", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/warrant-ir", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "typescript/game-input-frame", Language: "typescript"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
	}
	for _, changed := range typescriptGameInputFrameInputs {
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || !selected["typescript/game-input-frame"] {
			t.Fatalf("%s selected %v, err %v; want TypeScript GAME frame", changed, selected, err)
		}
		tsSelected, err := repositoryInputConsumersForChange([]string{changed}, packages, "typescript")
		wantTypeScript := map[string]bool{"typescript/game-input-frame": true}
		if changed == boardVMTypeScriptBaseConfigPath {
			wantTypeScript["typescript/board-vm-client"] = true
		}
		if err != nil || !reflect.DeepEqual(tsSelected, wantTypeScript) {
			t.Fatalf("typescript-only %s selected %v, err %v", changed, tsSelected, err)
		}
	}
	if selected, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/game-input-frame-v1/schema.json"}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/game-input-frame": true}) {
		t.Fatalf("schema-only selector = %v, err %v; want Rust-only frame consumer", selected, err)
	}
	for path, want := range map[string]bool{
		"code/specs/fixtures/game-input-frame-v1/cases.json":       true,
		"code/specs/fixtures/game-input-frame-v10/cases.json":      false,
		"code/specs/fixtures/game-input-frame-v1-old/cases.json":   false,
		"code/specs/fixtures/game-input-frame-v1":                  false,
		"code/specs/fixtures/other-game-input-frame-v1/cases.json": false,
		"code/specs/fixtures/game-input-frame-v1ish/cases.json":    false,
	} {
		if got := isGameInputFrameV1(path); got != want {
			t.Errorf("isGameInputFrameV1(%q) = %v, want %v", path, got, want)
		}
	}
	if !isTypeScriptGameInputFrameInput(".cargo/config.toml") ||
		isTypeScriptGameInputFrameInput(".cargo/config.toml.bak") ||
		isTypeScriptGameInputFrameInput("code/packages/rust/Cargo.toml.bak") ||
		isTypeScriptGameInputFrameInput("code/specs/fixtures/game-input-frame-v10/cases.json") {
		t.Fatal("TypeScript GAME proof-input predicate is not exact")
	}
}

func TestTypeScriptGameInputFrameHashSelectorAndBoundaryShareExactInputs(t *testing.T) {
	if !sort.StringsAreSorted(typescriptGameInputFrameInputs) {
		t.Fatalf("TypeScript game-input-frame hash inputs are not byte-sorted: %v", typescriptGameInputFrameInputs)
	}
	selectorInputs := repositoryInputsByPackage()["typescript/game-input-frame"]
	if selectorInputs == nil || !reflect.DeepEqual(selectorInputs.paths, typescriptGameInputFrameInputs) {
		t.Fatalf("selector inputs = %#v, want shared sorted list %v", selectorInputs, typescriptGameInputFrameInputs)
	}
	boundaryPath := filepath.Join(toolchainFixtureRepoRoot(t), "code/specs/fixtures/build-tool-v1/repository-source-input-boundary.json")
	data, err := os.ReadFile(boundaryPath)
	if err != nil {
		t.Fatal(err)
	}
	var boundary struct {
		Boundaries []struct {
			AppliesTo struct {
				ExactRoots []string `json:"exact_roots"`
			} `json:"applies_to"`
			Inputs []struct {
				Path string `json:"path"`
			} `json:"inputs"`
		} `json:"boundaries"`
	}
	if err := json.Unmarshal(data, &boundary); err != nil {
		t.Fatal(err)
	}
	boundaryInputs := make(map[string]bool)
	const packageRoot = "code/packages/typescript/game-input-frame"
	for _, row := range boundary.Boundaries {
		if !containsString(row.AppliesTo.ExactRoots, packageRoot) {
			continue
		}
		for _, input := range row.Inputs {
			boundaryInputs[input.Path] = true
		}
	}
	var sortedBoundaryInputs []string
	for input := range boundaryInputs {
		sortedBoundaryInputs = append(sortedBoundaryInputs, input)
	}
	sort.Strings(sortedBoundaryInputs)
	if !reflect.DeepEqual(sortedBoundaryInputs, typescriptGameInputFrameInputs) {
		t.Fatalf("exact-root boundary inputs = %v, want selector/hash inputs %v", sortedBoundaryInputs, typescriptGameInputFrameInputs)
	}
}

func TestBiquadSosFixtureSelectsAllLanguageConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/dsp-filters", Language: "python"},
		{Name: "rust/dsp-filters", Language: "rust"},
		{Name: "typescript/dsp-filters", Language: "typescript"},
	}
	for _, changed := range []string{
		"code/specs/fixtures/biquad-sos-v1/cases.json",
		"code/specs/fixtures/biquad-sos-v1/README.md",
	} {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		want := map[string]bool{
			"python/dsp-filters":     true,
			"rust/dsp-filters":       true,
			"typescript/dsp-filters": true,
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s selected %v, err %v; want all consumers", changed, got, err)
		}
		if got, err := repositoryInputConsumersForChange([]string{changed}, packages, "python"); err != nil || !reflect.DeepEqual(got, map[string]bool{"python/dsp-filters": true}) {
			t.Fatalf("python-only selection got %v, err %v", got, err)
		}
		if got, err := repositoryInputConsumersForChange([]string{changed}, packages, "typescript"); err != nil || !reflect.DeepEqual(got, map[string]bool{"typescript/dsp-filters": true}) {
			t.Fatalf("typescript-only selection got %v, err %v", got, err)
		}
		if got, err := repositoryInputConsumersForChange([]string{changed}, packages, "rust"); err != nil || !reflect.DeepEqual(got, map[string]bool{"rust/dsp-filters": true}) {
			t.Fatalf("rust-only selection got %v, err %v", got, err)
		}
	}
	for changed, shouldMatch := range map[string]bool{
		"code/specs/fixtures/biquad-sos-v1/cases.json":     true,
		"code/specs/fixtures/biquad-sos-v10/cases.json":    false,
		"code/specs/fixtures/biquad-sos-v1-old/cases.json": false,
		"code/specs/fixtures/biquad-sos-v1":                false,
		`code\specs\fixtures\biquad-sos-v1\cases.json`:     false,
	} {
		if got := isBiquadSosFixture(changed); got != shouldMatch {
			t.Errorf("isBiquadSosFixture(%q) = %v, want %v", changed, got, shouldMatch)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		if shouldMatch && len(selected) != 3 {
			t.Errorf("expected all consumers for %q, got %v", changed, selected)
		}
		if !shouldMatch && len(selected) != 0 {
			t.Errorf("lookalike %q selected consumers %v", changed, selected)
		}
	}
	for _, missing := range []string{"python", "rust", "typescript"} {
		available := make([]discovery.Package, 0, len(packages)-1)
		for _, pkg := range packages {
			if pkg.Language != missing {
				available = append(available, pkg)
			}
		}
		if _, err := repositoryInputConsumersForChange(
			[]string{"code/specs/fixtures/biquad-sos-v1/cases.json"}, available, "all",
		); err == nil {
			t.Errorf("missing %s fixture consumer must fail closed", missing)
		}
	}
}

// TestBoundedJSONDevDependencySelectsRustDSPFilters pins the test-only Cargo
// edge that makes bounded-json edits rerun the Rust Biquad/SOS consumer.
func TestBoundedJSONDevDependencySelectsRustDSPFilters(t *testing.T) {
	root := toolchainFixtureRepoRoot(t)
	packages, err := discovery.DiscoverPackages(filepath.Join(root, "code"))
	if err != nil {
		t.Fatal(err)
	}
	graph, triggers, err := resolver.ResolveWithTestTriggers(packages)
	if err != nil {
		t.Fatalf("the repository Cargo dependency graph must resolve: %v", err)
	}
	if _, err := graph.IndependentGroups(); err != nil {
		t.Fatalf("the build graph must remain acyclic: %v", err)
	}
	changed := map[string]bool{"rust/bounded-json": true}
	withoutTestTriggers := affectedForGraph(graph, changed, nil, false)
	withTestTriggers := affectedForGraphWithTriggers(graph, triggers, changed, nil, false)
	if withoutTestTriggers["rust/dsp-filters"] {
		t.Fatal("dsp-filters must not be selected through a normal build edge from bounded-json")
	}
	if !withTestTriggers["rust/dsp-filters"] {
		t.Fatal("a bounded-json edit must select dsp-filters through its Cargo dev-dependency")
	}
}

func TestHamurabiCorpusSelectsRegisteredRustConsumer(t *testing.T) {
	languages := []string{
		"rust", "go", "python", "typescript", "csharp", "fsharp", "java", "kotlin", "dart",
		"swift", "haskell", "c", "cpp", "ocaml", "ruby", "elixir", "lua", "perl",
	}
	packages := make([]discovery.Package, 0, len(languages))
	wantAll := make(map[string]bool, len(languages))
	for _, language := range languages {
		name := language + "/hamurabi"
		packages = append(packages, discovery.Package{Name: name, Language: language})
		wantAll[name] = true
	}
	corpus := []string{"code/specs/fixtures/hamurabi-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got, wantAll) {
		t.Fatalf("all-lane selection got %v, want %v", got, wantAll)
	}
	for _, language := range languages {
		packageName := language + "/hamurabi"
		got, err := repositoryInputConsumersForChange(corpus, packages, language)
		if err != nil || !reflect.DeepEqual(got, map[string]bool{packageName: true}) {
			t.Fatalf("%s-only selection got %v, err %v", language, got, err)
		}
	}
	for path, wantMatch := range map[string]bool{
		"code/specs/fixtures/hamurabi-v1/cases.json":     true,
		"code/specs/fixtures/hamurabi-v10/cases.json":    false,
		"code/specs/fixtures/hamurabi-v1":                false,
		"code/specs/fixtures/hamurabi-v1-old/cases.json": false,
	} {
		if got := isHamurabiCorpus(path); got != wantMatch {
			t.Errorf("isHamurabiCorpus(%q) = %v, want %v", path, got, wantMatch)
		}
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[1:], "rust"); err == nil {
		t.Fatal("missing registered Rust Hamurabi consumer must fail closed")
	}
}

func TestTrigReferenceCorpusSelectsConvertedPorts(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/trig", Language: "python"},
		{Name: "rust/trig", Language: "rust"},
		{Name: "typescript/trig", Language: "typescript"},
		{Name: "c/trig", Language: "c"},
		{Name: "cpp/trig", Language: "cpp"},
		{Name: "ruby/trig", Language: "ruby"},
		{Name: "haskell/trig", Language: "haskell"},
		{Name: "java/trig", Language: "java"},
		{Name: "kotlin/trig", Language: "kotlin"},
		{Name: "swift/trig", Language: "swift"},
		{Name: "csharp/trig", Language: "csharp"},
		{Name: "fsharp/trig", Language: "fsharp"},
		{Name: "lua/trig", Language: "lua"},
		{Name: "perl/trig", Language: "perl"},
		{Name: "elixir/trig", Language: "elixir"},
		{Name: "go/trig", Language: "go"},
		{Name: "dart/trig", Language: "dart"},
		{Name: "python/rng", Language: "python"},
	}
	for _, changed := range []string{
		"code/specs/fixtures/trig-reference-v1/edge.tsv",
		"code/specs/fixtures/trig-reference-v1/manifest.json",
		"code/specs/fixtures/trig-reference-v1/sweep-cw.tsv",
	} {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		if want := map[string]bool{"python/trig": true, "rust/trig": true, "typescript/trig": true, "c/trig": true, "cpp/trig": true, "ruby/trig": true, "haskell/trig": true, "java/trig": true, "kotlin/trig": true, "swift/trig": true, "csharp/trig": true, "fsharp/trig": true, "lua/trig": true, "perl/trig": true, "elixir/trig": true, "go/trig": true, "dart/trig": true}; !reflect.DeepEqual(got, want) {
			t.Fatalf("%s selected %v, want %v", changed, got, want)
		}
	}
	for _, lang := range []string{"python", "rust", "typescript", "c", "cpp", "ruby", "haskell", "java", "kotlin", "swift", "csharp", "fsharp", "lua", "perl", "elixir", "go", "dart"} {
		want := lang + "/trig"
		got, _ := repositoryInputConsumersForChange([]string{"code/specs/fixtures/trig-reference-v1/edge.tsv"}, packages, lang)
		if !reflect.DeepEqual(got, map[string]bool{want: true}) {
			t.Fatalf("%s-only run selected %v, want only %s", lang, got, want)
		}
	}
	for path, want := range map[string]bool{
		"code/specs/fixtures/trig-reference-v1/edge.tsv":  true,
		"code/specs/fixtures/trig-reference-v10/edge.tsv": false,
		"code/specs/fixtures/trig-reference-v1":           false,
		"code/specs/fixtures/phy00-phy01-v1/cases/x.json": false,
	} {
		if isTrigReferenceCorpus(path) != want {
			t.Errorf("isTrigReferenceCorpus(%q) != %v", path, want)
		}
	}
	// The generator, its oracle, the cross-checks and the validator select python/trig
	// too, because its BUILD runs the generator's --check; lookalikes select nothing.
	for path, want := range map[string]bool{
		"code/scripts/generate_trig_reference_fixture.py":         true,
		"code/scripts/generate_trig_reference_dart_fixtures.py":   true,
		"code/scripts/tests/test_trig_reference_dart_fixtures.py": true,
		"code/scripts/trig_ref_exact.py":                          true,
		"code/scripts/trig_ref_softfloat.py":                      true,
		"code/scripts/tests/test_trig_reference_fixture.py":       true,
		"code/scripts/trig_reference_xcheck/xcheck.c":             true,
		"code/scripts/trig_reference_xcheck/search.c":             true,
		"code/specs/fixtures/trig-reference-v1/manifest.json":     true,
		"code/scripts/generate_trig_reference_fixture.py.bak":     false,
		"code/scripts/trig_ref_exact.pyc":                         false,
		"code/scripts/trig_reference_xcheck2/x.c":                 false,
		"code/scripts/generate_other_fixture.py":                  false,
	} {
		if isTrigReferenceInput(path) != want {
			t.Errorf("isTrigReferenceInput(%q) != %v", path, want)
		}
		got, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		// The generator, oracle and cross-check select only python/trig, whose
		// BUILD runs --check (the Dart generator and its test too); a corpus
		// file selects every one of the seventeen converged ports.
		wantCount := 0
		if want {
			wantCount = 1
			if isTrigReferenceCorpus(path) {
				wantCount = 17
			}
		}
		if len(got) != wantCount || (want && !got["python/trig"]) {
			t.Errorf("%s selected %v, want %d consumers including python/trig", path, got, wantCount)
		}
	}
	// A converted port whose package is missing from discovery is a hard error,
	// never a silent skip.
	if _, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/trig-reference-v1/edge.tsv"}, nil, "all"); err == nil {
		t.Fatal("missing consumer must be an error")
	}
}

func TestCtCompareInputsSelectTheirConsumers(t *testing.T) {
	corpusLanes := []string{"dart", "haskell", "lua", "ocaml", "perl", "swift"}
	packages := []discovery.Package{
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "rust/test-bootstrap", Language: "rust"},
	}
	for _, lane := range corpusLanes {
		packages = append(packages, discovery.Package{Name: lane + "/ct-compare", Language: lane})
	}
	allCt := map[string]bool{"rust/ct-compare": true}
	for _, lane := range corpusLanes {
		allCt[lane+"/ct-compare"] = true
	}
	for _, tc := range []struct {
		input string
		want  map[string]bool
	}{
		// cases.json is read by every lane; the Rust adapter also owns the
		// TFV projection and the Python reference scripts.
		{"code/specs/fixtures/ct-compare-v1/cases.json", allCt},
		{"code/specs/fixtures/ct-compare-v1/cases.tfv", map[string]bool{"rust/ct-compare": true}},
		{"code/scripts/ct_compare_tfv.py", map[string]bool{"rust/ct-compare": true}},
		{"code/scripts/ct_compare_conformance.py", map[string]bool{"rust/ct-compare": true}},
	} {
		got, err := repositoryInputConsumersForChange([]string{tc.input}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, tc.want) {
			t.Fatalf("%s: got %v, err %v", tc.input, got, err)
		}
		if _, err := repositoryInputConsumersForChange([]string{tc.input}, packages[1:2], "all"); err == nil {
			t.Fatal("missing CT01 consumer must fail closed")
		}
		if got, err := repositoryInputConsumersForChange([]string{tc.input}, packages, "go"); err != nil || len(got) != 0 {
			t.Fatalf("single-language filtering: %v, %v", got, err)
		}
	}
	for _, path := range []string{
		"code/packages/rust/fixed-point/src.bak/lib.rs",
		"code/packages/rust/fixed-point/src-v2/lib.rs",
		"code/packages/rust/fixed-point/evidence.backup/proof.json",
		"code/packages/rust/fixed-point/evidence.bindings.bak",
		"code/packages/rust/fixed-point/../fixed-point/src/lib.rs",
	} {
		if isFixedPointReporterInput(path) || isFixedPointWarrantIRInput(path) {
			t.Errorf("fixed-point verifier selector accepted lookalike %q", path)
		}
	}
	// A single corpus lane is selectable on its own.
	got, err := repositoryInputConsumersForChange(
		[]string{"code/specs/fixtures/ct-compare-v1/cases.json"}, packages, "lua")
	if err != nil || !reflect.DeepEqual(got, map[string]bool{"lua/ct-compare": true}) {
		t.Fatalf("lua filter: got %v, err %v", got, err)
	}
	for _, input := range []string{
		"code/specs/fixtures/ct-compare-v10/cases.json",
		"code/specs/fixtures/ct-compare-v1",
		"docs/code/specs/fixtures/ct-compare-v1/cases.json",
		`code\specs\fixtures\ct-compare-v1\cases.json`,
		"code/scripts/ct_compare_tfv.pyc",
		"code/scripts/tests/test_ct_compare_tfv.py",
	} {
		if isCtCompareInput(input) {
			t.Errorf("lookalike selected CT01 consumer: %s", input)
		}
		if isCtCompareCorpus(input) {
			t.Errorf("lookalike selected a CT01 corpus lane: %s", input)
		}
	}
	if isCtCompareCorpus("code/specs/fixtures/ct-compare-v1/cases.tfv") ||
		isCtCompareCorpus("code/scripts/tfv.py") {
		t.Fatal("corpus lanes must not read the TFV projection or scripts")
	}
	if !isCtCompareInput("code/scripts/tfv.py") {
		t.Fatal("TFV reference changes must select the CT01 adapter too")
	}
}

func TestIsTestBootstrapInput(t *testing.T) {
	cases := []struct {
		path string
		want bool
	}{
		{"code/specs/fixtures/test-bootstrap-v1/cases.json", true},
		{"code/specs/fixtures/test-bootstrap-v1/cases.tfv", true},
		{"code/scripts/tfv.py", true},
		{"code/scripts/bootstrap_harness_conformance.py", true},
		// Lookalikes: another version, another fixture, the Python-only
		// oracle suite, and paths that merely contain the right words.
		{"code/specs/fixtures/test-bootstrap-v10/cases.json", false},
		{"code/specs/fixtures/test-bootstrap-v1", false},
		{"code/specs/fixtures/ct-compare-v1/cases.json", false},
		{"code/scripts/tests/test_bootstrap_harness_conformance.py", false},
		{"code/scripts/tfv.pyc", false},
		{"docs/code/specs/fixtures/test-bootstrap-v1/cases.json", false},
		{`code\specs\fixtures\test-bootstrap-v1\cases.json`, false},
	}
	for _, tc := range cases {
		if got := isTestBootstrapInput(tc.path); got != tc.want {
			t.Errorf("isTestBootstrapInput(%q) = %v, want %v", tc.path, got, tc.want)
		}
	}
}

func TestPythonBootstrapOracleInputsSelectTheirBuild(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "go/test-bootstrap", Language: "go"},
	}
	cases := map[string]map[string]bool{
		"code/scripts/tests/test_bootstrap_harness_conformance.py": {"python/test-bootstrap": true},
		"code/scripts/tests/test_fuzz_conformance.py":              {"python/test-bootstrap": true},
		"code/scripts/fuzz_conformance.py":                         {"python/test-bootstrap": true, "swift/test-bootstrap": true},
		"code/scripts/tests/test_fuzz_conformance.py.bak":          {},
		"code/specs/VER04za-warrant-generated-parsers.md":          {},
	}
	for path, want := range cases {
		t.Run(path, func(t *testing.T) {
			got, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("selected %v, want %v, error %v", got, want, err)
			}
		})
	}
}

func TestTestBootstrapCorpusSelectsTheHarness(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "rust/test-bootstrap", Language: "rust"},
		{Name: "dart/test-bootstrap", Language: "dart"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "haskell/test-bootstrap", Language: "haskell"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "ocaml/test-bootstrap", Language: "ocaml"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/test-bootstrap-v1/cases.tfv"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"go/test-bootstrap": true, "rust/test-bootstrap": true, "dart/test-bootstrap": true, "java/test-bootstrap": true, "swift/test-bootstrap": true, "elixir/test_bootstrap": true, "haskell/test-bootstrap": true, "perl/test-bootstrap": true, "ruby/test_bootstrap": true, "python/test-bootstrap": true, "lua/test_bootstrap": true, "kotlin/test-bootstrap": true, "csharp/test-bootstrap": true, "c/test-bootstrap": true, "cpp/test-bootstrap": true, "fsharp/test-bootstrap": true, "ocaml/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	gotJava, err := repositoryInputConsumersForChange(corpus, packages, "java")
	if err != nil || !reflect.DeepEqual(gotJava, map[string]bool{"java/test-bootstrap": true}) {
		t.Fatalf("java filter: got %v, err %v", gotJava, err)
	}
	gotElixir, err := repositoryInputConsumersForChange(corpus, packages, "elixir")
	if err != nil || !reflect.DeepEqual(gotElixir, map[string]bool{"elixir/test_bootstrap": true}) {
		t.Fatalf("elixir filter: got %v, err %v", gotElixir, err)
	}
	gotSwift, err := repositoryInputConsumersForChange(corpus, packages, "swift")
	if err != nil {
		t.Fatal(err)
	}
	if wantSwift := map[string]bool{"swift/test-bootstrap": true}; !reflect.DeepEqual(gotSwift, wantSwift) {
		t.Fatalf("swift filter: got %v, want %v", gotSwift, wantSwift)
	}
	gotHaskell, err := repositoryInputConsumersForChange(corpus, packages, "haskell")
	if err != nil {
		t.Fatal(err)
	}
	if wantHaskell := map[string]bool{"haskell/test-bootstrap": true}; !reflect.DeepEqual(gotHaskell, wantHaskell) {
		t.Fatalf("haskell filter: got %v, want %v", gotHaskell, wantHaskell)
	}
	gotGo, err := repositoryInputConsumersForChange(corpus, packages, "go")
	if err != nil {
		t.Fatal(err)
	}
	if wantGo := map[string]bool{"go/test-bootstrap": true}; !reflect.DeepEqual(gotGo, wantGo) {
		t.Fatalf("go filter: got %v, want %v", gotGo, wantGo)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[1:], "go"); err == nil {
		t.Fatal("a corpus change with go/test-bootstrap missing must fail closed")
	}
	gotPython, err := repositoryInputConsumersForChange(corpus, packages, "python")
	if err != nil {
		t.Fatal(err)
	}
	if wantPython := map[string]bool{"python/test-bootstrap": true}; !reflect.DeepEqual(gotPython, wantPython) {
		t.Fatalf("python filter: got %v, want %v", gotPython, wantPython)
	}
	gotOcaml, err := repositoryInputConsumersForChange(corpus, packages, "ocaml")
	if err != nil {
		t.Fatal(err)
	}
	if wantOcaml := map[string]bool{"ocaml/test-bootstrap": true}; !reflect.DeepEqual(gotOcaml, wantOcaml) {
		t.Fatalf("ocaml filter: got %v, want %v", gotOcaml, wantOcaml)
	}
	gotKotlin, err := repositoryInputConsumersForChange(corpus, packages, "kotlin")
	if err != nil {
		t.Fatal(err)
	}
	if wantKotlin := map[string]bool{"kotlin/test-bootstrap": true}; !reflect.DeepEqual(gotKotlin, wantKotlin) {
		t.Fatalf("kotlin filter: got %v, want %v", gotKotlin, wantKotlin)
	}
	gotFsharp, err := repositoryInputConsumersForChange(corpus, packages, "fsharp")
	if err != nil {
		t.Fatal(err)
	}
	if wantFsharp := map[string]bool{"fsharp/test-bootstrap": true}; !reflect.DeepEqual(gotFsharp, wantFsharp) {
		t.Fatalf("fsharp filter: got %v, want %v", gotFsharp, wantFsharp)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[17:], "all"); err == nil {
		t.Fatal("a corpus change with the harness missing must fail closed")
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[:1], "all"); err == nil {
		t.Fatal("a corpus change with csharp/test-bootstrap missing must fail closed")
	}
	var withoutFsharp []discovery.Package
	for _, pkg := range packages {
		if pkg.Name != "fsharp/test-bootstrap" {
			withoutFsharp = append(withoutFsharp, pkg)
		}
	}
	if _, err := repositoryInputConsumersForChange(corpus, withoutFsharp, "fsharp"); err == nil {
		t.Fatal("a corpus change with fsharp/test-bootstrap missing must fail closed")
	}
	if got, err := repositoryInputConsumersForChange(corpus, packages, "lua"); err != nil || !reflect.DeepEqual(got, map[string]bool{"lua/test_bootstrap": true}) {
		t.Fatalf("lua-only filter got %v, err %v", got, err)
	}
	var withoutLua []discovery.Package
	for _, pkg := range packages {
		if pkg.Name != "lua/test_bootstrap" {
			withoutLua = append(withoutLua, pkg)
		}
	}
	if _, err := repositoryInputConsumersForChange(corpus, withoutLua, "lua"); err == nil {
		t.Fatal("a corpus change with lua/test_bootstrap missing must fail closed")
	}
}

func TestPbtV1CorpusPathMatcher(t *testing.T) {
	cases := []struct {
		path string
		want bool
	}{
		{"code/specs/fixtures/pbt-v1/cases.json", true},
		{"code/specs/fixtures/pbt-v1/cases.tfv", true},
		{"code/specs/fixtures/pbt-v10/cases.json", false},
		{"code/specs/fixtures/rng-v1/cases.json", false},
		{"code/specs/VER05-property-engine.md", false},
	}
	for _, tc := range cases {
		if got := isPbtV1Corpus(tc.path); got != tc.want {
			t.Errorf("isPbtV1Corpus(%q) = %v, want %v", tc.path, got, tc.want)
		}
	}
}

func TestPbtV1CorpusSelectsThePythonEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "python")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"python/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[1:], "python"); err == nil {
		t.Fatal("a corpus change with the engine package missing must fail closed")
	}
}

func TestPbtV1CorpusSelectsTheOCamlEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "ocaml/test-bootstrap", Language: "ocaml"},
		{Name: "ocaml/ct-compare", Language: "ocaml"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "ocaml")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"ocaml/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("ocaml filter: got %v, want %v", got, want)
	}
	// The TFV rendering beside the JSON is part of the same corpus directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.tfv"}, packages, "ocaml"); err != nil || !got["ocaml/test-bootstrap"] {
		t.Fatalf("cases.tfv must select the OCaml engine: %v %v", got, err)
	}
	// Fail closed: the corpus changed but the OCaml engine package is missing.
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:1:1], packages[2:]...), "ocaml"); err == nil {
		t.Fatal("a corpus change with the OCaml engine package missing must fail closed")
	}
	// The embedded copy and the engine's own sources are selected by the package, not by the corpus row.
	for _, own := range []string{
		"code/packages/ocaml/test-bootstrap/test/corpus_data.ml",
		"code/packages/ocaml/test-bootstrap/src/gen.ml",
	} {
		if got, err := repositoryInputConsumersForChange([]string{own}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select the corpus row: %v %v", own, got, err)
		}
	}
	// The CT01 row for the same language stays distinct from the pbt-v1 row.
	ct, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/ct-compare-v1/cases.json"}, packages, "ocaml")
	if err != nil || !reflect.DeepEqual(ct, map[string]bool{"ocaml/ct-compare": true}) {
		t.Fatalf("ct-compare corpus must select only ocaml/ct-compare: %v %v", ct, err)
	}
}

func TestFuzzV1CorpusPathMatcher(t *testing.T) {
	cases := []struct {
		path string
		want bool
	}{
		{"code/specs/fixtures/fuzz-v1/cases.json", true},
		{"code/specs/fixtures/fuzz-v1/cases.tfv", true},
		{"code/specs/fixtures/fuzz-v10/cases.json", false},
		{"code/specs/fixtures/pbt-v1/cases.json", false},
		{"code/specs/VER06-coverage-guided-fuzz-engine.md", false},
	}
	for _, tc := range cases {
		if got := isFuzzV1Corpus(tc.path); got != tc.want {
			t.Errorf("isFuzzV1Corpus(%q) = %v, want %v", tc.path, got, tc.want)
		}
	}
}

func TestFuzzV1CorpusSelectsThePythonEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "dart/fuzz", Language: "dart"},
	}
	corpus := []string{"code/specs/fixtures/fuzz-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]bool{"c/test-bootstrap": true, "cpp/test-bootstrap": true, "csharp/test-bootstrap": true, "elixir/test_bootstrap": true, "fsharp/test-bootstrap": true, "go/test-bootstrap": true, "java/test-bootstrap": true, "kotlin/test-bootstrap": true, "lua/test_bootstrap": true, "perl/test-bootstrap": true, "python/test-bootstrap": true, "ruby/test_bootstrap": true, "swift/test-bootstrap": true, "dart/fuzz": true}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	got, err = repositoryInputConsumersForChange(corpus, packages, "python")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"python/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("python filter: got %v, want %v", got, want)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[:4], "python"); err == nil {
		t.Fatal("a corpus change with the engine package missing must fail closed")
	}
	got, err = repositoryInputConsumersForChange(corpus, packages, "kotlin")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"kotlin/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("kotlin filter: got %v, want %v", got, want)
	}
	// The Kotlin fuzz binding is a consumer in its own right: dropping it fails closed.
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:4:4], packages[5:]...), "kotlin"); err == nil {
		t.Fatal("a fuzz-v1 corpus change with the Kotlin binding package missing must fail closed")
	}
}

func TestPbtV1CorpusSelectsTheJavaEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "haskell/test-bootstrap", Language: "haskell"},
		{Name: "ocaml/test-bootstrap", Language: "ocaml"},
		{Name: "dart/pbt", Language: "dart"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]bool{"c/test-bootstrap": true, "cpp/test-bootstrap": true, "csharp/test-bootstrap": true, "elixir/test_bootstrap": true, "fsharp/test-bootstrap": true, "go/test-bootstrap": true, "haskell/test-bootstrap": true, "java/test-bootstrap": true, "kotlin/test-bootstrap": true, "lua/test_bootstrap": true, "ocaml/test-bootstrap": true, "perl/test-bootstrap": true, "python/test-bootstrap": true, "ruby/test_bootstrap": true, "swift/test-bootstrap": true, "dart/pbt": true}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	got, err = repositoryInputConsumersForChange(corpus, packages, "java")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"java/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("java filter: got %v, want %v", got, want)
	}
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:2:2], packages[3:]...), "java"); err == nil {
		t.Fatal("a corpus change with the Java engine package missing must fail closed")
	}
	// A change to the Java package's own tests is not a corpus change.
	if got, err := repositoryInputConsumersForChange([]string{"code/packages/java/test-bootstrap/src/test/java/com/codingadventures/testbootstrap/pbt/CorpusConformanceTest.java"}, packages, "all"); err != nil || len(got) != 0 {
		t.Fatalf("an engine-source change is selected by its package, not the corpus row: %v %v", got, err)
	}
}

func TestPbtV1CorpusSelectsTheCSharpEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "haskell/test-bootstrap", Language: "haskell"},
		{Name: "ocaml/test-bootstrap", Language: "ocaml"},
		{Name: "dart/pbt", Language: "dart"},
		{Name: "csharp/board-vm-protocol", Language: "csharp"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]bool{"c/test-bootstrap": true, "cpp/test-bootstrap": true, "csharp/test-bootstrap": true, "elixir/test_bootstrap": true, "fsharp/test-bootstrap": true, "go/test-bootstrap": true, "haskell/test-bootstrap": true, "java/test-bootstrap": true, "kotlin/test-bootstrap": true, "lua/test_bootstrap": true, "ocaml/test-bootstrap": true, "perl/test-bootstrap": true, "python/test-bootstrap": true, "ruby/test_bootstrap": true, "swift/test-bootstrap": true, "dart/pbt": true}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	got, err = repositoryInputConsumersForChange(corpus, packages, "csharp")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"csharp/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("csharp filter: got %v, want %v", got, want)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[1:], "csharp"); err == nil {
		t.Fatal("a corpus change with the C# engine package missing must fail closed")
	}
	// Root tests are excluded from the shared source glob, while Pbt/Corpus.cs is
	// a declared source input for the C# protocol package.
	for _, tc := range []struct {
		path string
		want map[string]bool
	}{
		{"code/packages/csharp/test-bootstrap/tests/CodingAdventures.TestBootstrap.Tests/CorpusConformanceTests.cs", map[string]bool{}},
		{"code/packages/csharp/test-bootstrap/Pbt/Corpus.cs", map[string]bool{"csharp/board-vm-protocol": true}},
	} {
		got, err := repositoryInputConsumersForChange([]string{tc.path}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, tc.want) {
			t.Fatalf("%s selected %v, err %v; want %v", tc.path, got, err, tc.want)
		}
	}
}

func TestPbtV1CorpusSelectsTheCEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "c")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"c/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("c filter: got %v, want %v", got, want)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[1:], "c"); err == nil {
		t.Fatal("a corpus change with the C engine package missing must fail closed")
	}
	// The TFV rendering of the corpus is part of the same directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.tfv"}, packages, "c"); err != nil || !got["c/test-bootstrap"] {
		t.Fatalf("cases.tfv must select the C engine: %v %v", got, err)
	}
	// The fuzz-v1 corpus and the Go vector table select it through their own rows (VER06j); see
	// TestFuzzV1CorpusAndGoVectorsSelectTheCEngine.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/fuzz-v1/cases.json"}, packages, "c"); err != nil || !got["c/test-bootstrap"] {
		t.Fatalf("fuzz-v1 must select the C package: %v %v", got, err)
	}
	// A change to the C package's own tests or sources is not a corpus change.
	for _, own := range []string{
		"code/packages/c/test-bootstrap/tests/test_corpus.c",
		"code/packages/c/test-bootstrap/src/pbt_corpus.c",
	} {
		if got, err := repositoryInputConsumersForChange([]string{own}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("an engine-source change is selected by its package, not the corpus row: %v %v", got, err)
		}
	}
}

func TestPbtV1CorpusSelectsTheCppBinding(t *testing.T) {
	packages := []discovery.Package{
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "cpp")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"cpp/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("cpp filter: got %v, want %v", got, want)
	}
	// The C and C++ rows stay distinct: each lane is selected by its own filter.
	got, err = repositoryInputConsumersForChange(corpus, packages, "c")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"c/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("c filter must not select the C++ binding: got %v, want %v", got, want)
	}
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:1:1], packages[2:]...), "cpp"); err == nil {
		t.Fatal("a corpus change with the C++ binding package missing must fail closed")
	}
	// The TFV rendering of the corpus is part of the same directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.tfv"}, packages, "cpp"); err != nil || !got["cpp/test-bootstrap"] {
		t.Fatalf("cases.tfv must select the C++ binding: %v %v", got, err)
	}
	// The fuzz corpus IS a C++ input too, since the fuzz binding (VER06k) replays it.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/fuzz-v1/cases.json"}, packages, "cpp"); err != nil || !got["cpp/test-bootstrap"] {
		t.Fatalf("fuzz-v1 must select the C++ package: %v %v", got, err)
	}
	// A change to the C++ package's own tests or header is not a corpus change.
	for _, own := range []string{
		"code/packages/cpp/test-bootstrap/tests/test_corpus.cpp",
		"code/packages/cpp/test-bootstrap/include/test_bootstrap.hpp",
	} {
		if got, err := repositoryInputConsumersForChange([]string{own}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("a binding-source change is selected by its package, not the corpus row: %v %v", got, err)
		}
	}
}

func TestPbtV1CorpusSelectsTheKotlinBinding(t *testing.T) {
	packages := []discovery.Package{
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "kotlin")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"kotlin/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("kotlin filter: got %v, want %v", got, want)
	}
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:1:1], packages[2:]...), "kotlin"); err == nil {
		t.Fatal("a corpus change with the Kotlin binding package missing must fail closed")
	}
	// A change to the Kotlin package's own tests is not a corpus change.
	if got, err := repositoryInputConsumersForChange([]string{"code/packages/kotlin/test-bootstrap/src/test/kotlin/com/codingadventures/testbootstrapkt/CorpusConformanceTest.kt"}, packages, "all"); err != nil || len(got) != 0 {
		t.Fatalf("a binding-source change is selected by its package, not the corpus row: %v %v", got, err)
	}
}

func TestFuzzV1CorpusSelectsTheFSharpBinding(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/fuzz-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "fsharp")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"fsharp/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("fsharp filter: got %v, want %v", got, want)
	}
	// The strict TFV twin of the corpus selects it too, and the Go reference vectors do not:
	// the F# binding does not read them (VER06m section 7).
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/fuzz-v1/cases.tfv"}, packages, "fsharp"); err != nil || !got["fsharp/test-bootstrap"] {
		t.Fatalf("cases.tfv must select the F# binding: %v %v", got, err)
	}
	if got, err := repositoryInputConsumersForChange([]string{"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go"}, packages, "fsharp"); err != nil || len(got) != 0 {
		t.Fatalf("the Go reference vectors must not select the F# binding: %v %v", got, err)
	}
	// Dropping the F# package while the corpus changes must fail closed.
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:1:1], packages[2:]...), "fsharp"); err == nil {
		t.Fatal("a fuzz-v1 change with the F# binding package missing must fail closed")
	}
	// The pbt-v1 corpus and the fuzz-v1 corpus stay distinct.
	if isFuzzV1Corpus("code/specs/fixtures/pbt-v1/cases.json") {
		t.Fatal("pbt-v1 must not match the fuzz-v1 matcher")
	}
}

func TestPbtV1CorpusSelectsTheFSharpBinding(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "fsharp")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"fsharp/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("fsharp filter: got %v, want %v", got, want)
	}
	// Dropping the F# package while the corpus changes must fail closed.
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:1:1], packages[2:]...), "fsharp"); err == nil {
		t.Fatal("a corpus change with the F# binding package missing must fail closed")
	}
	// A change to the F# package's own tests or sources is not a corpus change.
	for _, own := range []string{
		"code/packages/fsharp/test-bootstrap/tests/CodingAdventures.TestBootstrap.FSharp.Tests/FsCorpusRunner.fs",
		"code/packages/fsharp/test-bootstrap/TestBootstrap.fs",
	} {
		if got, err := repositoryInputConsumersForChange([]string{own}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("a binding-source change is selected by its package, not the corpus row: %v %v", got, err)
		}
	}
}

func TestPbtV1CorpusSelectsTheGoEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "haskell/test-bootstrap", Language: "haskell"},
		{Name: "ocaml/test-bootstrap", Language: "ocaml"},
		{Name: "dart/pbt", Language: "dart"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]bool{"c/test-bootstrap": true, "cpp/test-bootstrap": true, "csharp/test-bootstrap": true, "elixir/test_bootstrap": true, "fsharp/test-bootstrap": true, "go/test-bootstrap": true, "haskell/test-bootstrap": true, "java/test-bootstrap": true, "kotlin/test-bootstrap": true, "lua/test_bootstrap": true, "ocaml/test-bootstrap": true, "perl/test-bootstrap": true, "python/test-bootstrap": true, "ruby/test_bootstrap": true, "swift/test-bootstrap": true, "dart/pbt": true}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	got, err = repositoryInputConsumersForChange(corpus, packages, "go")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"go/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("go filter: got %v, want %v", got, want)
	}
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:1:1], packages[2:]...), "go"); err == nil {
		t.Fatal("a corpus change with the Go engine package missing must fail closed")
	}
	// A change to the Go package's own tests is not a corpus change.
	if got, err := repositoryInputConsumersForChange([]string{"code/packages/go/test-bootstrap/pbt/corpus_test.go"}, packages, "all"); err != nil || len(got) != 0 {
		t.Fatalf("an engine-source change is selected by its package, not the corpus row: %v %v", got, err)
	}
}

func TestPbtV1CorpusSelectsTheHaskellEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "haskell/test-bootstrap", Language: "haskell"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "haskell/ct-compare", Language: "haskell"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "haskell")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"haskell/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("haskell filter: got %v, want %v", got, want)
	}
	// The generated TFV beside the JSON is part of the corpus directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.tfv"}, packages, "haskell"); err != nil || !got["haskell/test-bootstrap"] {
		t.Fatalf("cases.tfv must select the Haskell engine too: %v %v", got, err)
	}
	// Dropping the Haskell package while the corpus changes must fail closed.
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:1:1], packages[2:]...), "haskell"); err == nil {
		t.Fatal("a corpus change with the Haskell engine package missing must fail closed")
	}
	// The other lanes' corpus rows are untouched: the Java filter still selects only Java.
	if got, err := repositoryInputConsumersForChange(corpus, packages, "java"); err != nil || !reflect.DeepEqual(got, map[string]bool{"java/test-bootstrap": true}) {
		t.Fatalf("java filter must be unaffected: %v %v", got, err)
	}
	// A change to the Haskell package's own tests or sources is not a corpus change.
	for _, own := range []string{
		"code/packages/haskell/test-bootstrap/test/CorpusSpec.hs",
		"code/packages/haskell/test-bootstrap/src/CodingAdventures/TestBootstrap/Pbt/Corpus.hs",
	} {
		if got, err := repositoryInputConsumersForChange([]string{own}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("an engine-source change is selected by its package, not the corpus row: %v %v", got, err)
		}
	}
}

func TestPbtV1CorpusSelectsThePerlEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "perl")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"perl/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("perl filter: got %v, want %v", got, want)
	}
	// The generated TFV beside the JSON is part of the corpus directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.tfv"}, packages, "perl"); err != nil || !got["perl/test-bootstrap"] {
		t.Fatalf("cases.tfv must select the Perl engine too: %v %v", got, err)
	}
	// With the Perl engine package missing the change must fail closed.
	without := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
	}
	if _, err := repositoryInputConsumersForChange(corpus, without, "perl"); err == nil {
		t.Fatal("a corpus change with the Perl engine package missing must fail closed")
	}
	// A neighbouring fixture directory is not this corpus.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v10/cases.json"}, packages, "perl"); err != nil || len(got) != 0 {
		t.Fatalf("pbt-v10 must not select the Perl engine: %v %v", got, err)
	}
	// Editing the package's own sources is not a corpus change.
	if got, err := repositoryInputConsumersForChange([]string{"code/packages/perl/test-bootstrap/t/08-corpus.t"}, packages, "all"); err != nil || len(got) != 0 {
		t.Fatalf("package-local edits must not select the Perl engine through the corpus row: %v %v", got, err)
	}
}

func TestPbtV1CorpusSelectsTheRubyEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "ruby")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"ruby/test_bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("ruby filter: got %v, want %v", got, want)
	}
	// The generated TFV beside the JSON is part of the corpus directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.tfv"}, packages, "ruby"); err != nil || !got["ruby/test_bootstrap"] {
		t.Fatalf("cases.tfv must select the Ruby engine too: %v %v", got, err)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[:4], "ruby"); err == nil {
		t.Fatal("a corpus change with the Ruby engine package missing must fail closed")
	}
	// The fuzz-v1 corpus is a Ruby input too (test_fuzz_corpus.rb, VER06i), through its own row.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/fuzz-v1/cases.json"}, packages, "ruby"); err != nil || !got["ruby/test_bootstrap"] {
		t.Fatalf("fuzz-v1 must select the Ruby engine: %v %v", got, err)
	}
	// A change to the Ruby package's own tests is not a corpus change.
	if got, err := repositoryInputConsumersForChange([]string{"code/packages/ruby/test_bootstrap/test/test_corpus_conformance.rb"}, packages, "all"); err != nil || len(got) != 0 {
		t.Fatalf("an engine-source change is selected by its package, not the corpus row: %v %v", got, err)
	}
}

func TestFuzzV1CorpusSelectsTheGoEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/fuzz-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "go")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"go/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	// The generated TFV beside the JSON is part of the corpus directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/fuzz-v1/cases.tfv"}, packages, "go"); err != nil || !got["go/test-bootstrap"] {
		t.Fatalf("cases.tfv must select the engine too: %v %v", got, err)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[1:], "go"); err == nil {
		t.Fatal("a corpus change with the Go engine package missing must fail closed")
	}
	// Neighbouring fixture directories and the pbt corpus are not this corpus.
	for _, other := range []string{"code/specs/fixtures/fuzz-v10/cases.json", "code/specs/fixtures/fuzz-v2/cases.json", "code/packages/go/test-bootstrap/fuzz/corpus_test.go"} {
		if got, err := repositoryInputConsumersForChange([]string{other}, packages, "go"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select the corpus row: %v %v", other, got, err)
		}
	}
	if isFuzzV1Corpus("code/specs/fixtures/pbt-v1/cases.json") || isPbtV1Corpus("code/specs/fixtures/fuzz-v1/cases.json") {
		t.Fatal("the pbt-v1 and fuzz-v1 corpora must stay distinct")
	}
}

func TestFuzzV1CorpusSelectsTheJavaEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "dart/fuzz", Language: "dart"},
	}
	corpus := []string{"code/specs/fixtures/fuzz-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]bool{"c/test-bootstrap": true, "cpp/test-bootstrap": true, "csharp/test-bootstrap": true, "elixir/test_bootstrap": true, "fsharp/test-bootstrap": true, "go/test-bootstrap": true, "java/test-bootstrap": true, "kotlin/test-bootstrap": true, "lua/test_bootstrap": true, "perl/test-bootstrap": true, "python/test-bootstrap": true, "ruby/test_bootstrap": true, "swift/test-bootstrap": true, "dart/fuzz": true}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	got, err = repositoryInputConsumersForChange(corpus, packages, "java")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"java/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("java filter: got %v, want %v", got, want)
	}
	// The generated TFV beside the JSON is part of the corpus directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/fuzz-v1/cases.tfv"}, packages, "java"); err != nil || !got["java/test-bootstrap"] {
		t.Fatalf("cases.tfv must select the engine too: %v %v", got, err)
	}
	// A corpus change with the Java engine package missing must fail closed.
	if _, err := repositoryInputConsumersForChange(corpus, append(packages[:3:3], packages[4:]...), "java"); err == nil {
		t.Fatal("a fuzz-v1 corpus change with the Java engine package missing must fail closed")
	}
	// Neighbouring fixture directories and the Java package's own files are not this corpus.
	for _, other := range []string{
		"code/specs/fixtures/fuzz-v10/cases.json",
		"code/specs/fixtures/fuzz-v2/cases.json",
		"code/packages/java/test-bootstrap/src/test/java/com/codingadventures/testbootstrap/fuzz/FuzzCorpusConformanceTest.java",
	} {
		if got, err := repositoryInputConsumersForChange([]string{other}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select the corpus row: %v %v", other, got, err)
		}
	}
	// The pbt-v1 corpus selects the Java package through its own row, and the two stay distinct.
	got, err = repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.json"}, packages, "java")
	if err != nil || !got["java/test-bootstrap"] {
		t.Fatalf("pbt-v1 must still select the Java engine: %v %v", got, err)
	}
	if isFuzzV1Corpus("code/specs/fixtures/pbt-v1/cases.json") || isPbtV1Corpus("code/specs/fixtures/fuzz-v1/cases.json") {
		t.Fatal("the pbt-v1 and fuzz-v1 corpora must stay distinct")
	}
}

func TestFuzzInputsSelectTheCppBinding(t *testing.T) {
	packages := []discovery.Package{
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	// The fuzz-v1 corpus (JSON and its TFV twin) and the Go reference vectors are both read by the
	// C++ fuzz binding's tests (VER06k), each through its own row.
	for _, changed := range []string{
		"code/specs/fixtures/fuzz-v1/cases.json",
		"code/specs/fixtures/fuzz-v1/cases.tfv",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go",
	} {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "cpp")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"cpp/test-bootstrap": true}) {
			t.Fatalf("%s must select exactly the C++ binding under the cpp filter: %v %v", changed, got, err)
		}
		// The C engine reads the same inputs through its own rows, and the filters stay separate.
		got, err = repositoryInputConsumersForChange([]string{changed}, packages, "c")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"c/test-bootstrap": true}) {
			t.Fatalf("%s must select exactly the C package under the c filter: %v %v", changed, got, err)
		}
		// Dropping the C++ package while the input changes fails closed.
		if _, err := repositoryInputConsumersForChange([]string{changed}, append(packages[:1:1], packages[2:]...), "cpp"); err == nil {
			t.Fatalf("a change to %s with the C++ binding package missing must fail closed", changed)
		}
	}
	// The binding's own sources are selected by the package, not by a corpus row.
	for _, own := range []string{
		"code/packages/cpp/test-bootstrap/include/fuzz_bootstrap.hpp",
		"code/packages/cpp/test-bootstrap/tests/test_fuzz_corpus.cpp",
		"code/specs/VER06k-cpp-fuzz-binding.md",
	} {
		if got, err := repositoryInputConsumersForChange([]string{own}, packages, "cpp"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select a corpus row: %v %v", own, got, err)
		}
	}
}

func TestGoFuzzReferenceVectorsSelectTheJavaEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "swift/test-bootstrap", Language: "swift"},
	}
	vectors := []string{"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go"}
	got, err := repositoryInputConsumersForChange(vectors, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"c/test-bootstrap": true, "cpp/test-bootstrap": true, "csharp/test-bootstrap": true, "elixir/test_bootstrap": true, "java/test-bootstrap": true, "lua/test_bootstrap": true, "perl/test-bootstrap": true, "ruby/test_bootstrap": true, "swift/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	if _, err := repositoryInputConsumersForChange(vectors, packages[:2], "java"); err == nil {
		t.Fatal("a vector-table change with the Java engine package missing must fail closed")
	}
	for _, other := range []string{
		"code/packages/go/test-bootstrap/fuzz/mutate_test.go",
		"code/packages/go/test-bootstrap/fuzz/testdata/gen_reference_vectors.py",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go.bak",
	} {
		if got, err := repositoryInputConsumersForChange([]string{other}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select the vector row: %v %v", other, got, err)
		}
	}
}

func TestNativePerlBuildInputsSelectTheirRuntimeConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "perl/conduit", Language: "perl"},
		{Name: "perl/irc-server-native", Language: "perl"},
		{Name: "perl/programs/conduit-hello", Language: "perl"},
		{Name: "perl/gf256_native", Language: "perl"},
		{Name: "perl/polynomial_native", Language: "perl"},
		{Name: "perl/paint_codec_png_native", Language: "perl"},
	}
	want := map[string]bool{
		"perl/conduit":                true,
		"perl/irc-server-native":      true,
		"perl/programs/conduit-hello": true,
		"perl/gf256_native":           true,
		"perl/polynomial_native":      true,
		"perl/paint_codec_png_native": true,
	}
	for _, input := range []string{
		"code/scripts/check-perl-extension-windows.ps1",
		"code/packages/rust/perl-bridge/Cargo.toml",
		"code/packages/rust/perl-bridge/build.rs",
		"code/packages/rust/perl-bridge/src/perl_bridge_shim.c",
		"code/packages/rust/perl-bridge/src/lib.rs",
	} {
		for _, language := range []string{"all", "perl"} {
			got, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("%s (%s): got %v, err %v; want all native Perl consumers", input, language, got, err)
			}
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[:2], "all"); err == nil {
			t.Fatalf("%s: a missing runtime consumer must fail closed", input)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, nil, "go"); err != nil || len(got) != 0 {
			t.Fatalf("%s: another language should not select Perl: %v, %v", input, got, err)
		}
	}
	for _, other := range []string{
		"code/scripts/check-perl-extension-windows.ps1.bak",
		"code/packages/rust/perl-bridge/README.md",
		"code/packages/rust/perl-bridge-other/src/lib.rs",
	} {
		got, err := repositoryInputConsumersForChange([]string{other}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Fatalf("unrelated input %s selected %v: %v", other, got, err)
		}
	}
}

func TestNativePerlRecipesRequestRustForHelperOnlyChanges(t *testing.T) {
	root := findRepoRoot("")
	names := []string{
		"perl/conduit", "perl/irc-server-native", "perl/programs/conduit-hello",
		"perl/gf256_native", "perl/polynomial_native", "perl/paint_codec_png_native",
	}
	paths := []string{
		"code/packages/perl/conduit", "code/packages/perl/irc-server-native", "code/programs/perl/conduit-hello",
		"code/packages/perl/gf256_native", "code/packages/perl/polynomial_native", "code/packages/perl/paint_codec_png_native",
	}
	for _, platform := range []string{"linux", "darwin", "windows"} {
		var packages []discovery.Package
		for i, path := range paths {
			fronts := make(map[string]string)
			for _, front := range []string{"BUILD", "BUILD_windows"} {
				raw, err := os.ReadFile(filepath.Join(root, filepath.FromSlash(path), front))
				if err != nil {
					t.Fatal(err)
				}
				fronts[front] = string(raw)
			}
			packages = append(packages, discovery.Package{
				Name: names[i], Language: "perl",
				ExtraToolchains: discovery.ExtraToolchainsForSnapshot(fronts, platform),
			})
		}
		consumers, err := repositoryInputConsumersForChange(
			[]string{"code/scripts/check-perl-extension-windows.ps1"}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		needed := computeLanguagesNeeded(packages, consumers, false, nil)
		if !needed["perl"] || !needed["rust"] {
			t.Fatalf("%s helper-only edit needs Perl and Rust: %v", platform, needed)
		}
		registry, err := cigates.Load(filepath.Join(root, filepath.FromSlash(cigates.DefaultRegistryPath)))
		if err != nil {
			t.Fatal(err)
		}
		verdicts, err := cigates.Evaluate(registry, consumers,
			[]string{"code/scripts/check-perl-extension-windows.ps1"}, false)
		if err != nil {
			t.Fatal(err)
		}
		if !verdicts["build-windows-os-suites"] {
			t.Fatalf("%s helper-only plan must execute the Windows native suite", platform)
		}
	}
}

func TestRepositoryInputConsumersForChange(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/mosaic-package-resolver", Language: "rust"},
		{Name: "mosaic/mosaic-pkg-toolkit", Language: "mosaic"},
	}
	mll := []string{"code/programs/mosaic/task-app/src/TaskApp.mll"}

	cases := []struct {
		name     string
		changed  []string
		packages []discovery.Package
		language string
		want     map[string]bool
		wantErr  bool
	}{
		{"mosaic source selects the guard", mll, packages, "all", map[string]bool{"rust/mosaic-package-resolver": true}, false},
		{"rust-only invocation still selects it", mll, packages, "rust", map[string]bool{"rust/mosaic-package-resolver": true}, false},
		{"other single-language invocation does not", mll, packages, "mosaic", map[string]bool{}, false},
		{"unrelated change selects nothing", []string{"code/packages/mosaic/mosaic-pkg-toolkit/README.md"}, packages, "all", map[string]bool{}, false},
		{"empty change list selects nothing", []string{}, packages, "all", map[string]bool{}, false},
		{"nil change list is fallback mode", nil, packages, "all", nil, false},
		{"missing guard is an error", mll, packages[1:], "all", nil, true},
		{"missing guard is irrelevant to another language", mll, packages[1:], "mosaic", map[string]bool{}, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := repositoryInputConsumersForChange(tc.changed, tc.packages, tc.language)
			if (err != nil) != tc.wantErr {
				t.Fatalf("error = %v, wantErr %v", err, tc.wantErr)
			}
			if !reflect.DeepEqual(got, tc.want) {
				t.Fatalf("got %v, want %v", got, tc.want)
			}
		})
	}
}

func TestHistoricalUnixFixtureRoutesOnlyActualReaders(t *testing.T) {
	for _, consumer := range repositoryInputConsumers {
		if consumer.name == "ruby/unix-history-simulator" {
			t.Fatal("historical Unix fixture must not register the nonexistent hyphenated Ruby package")
		}
	}
	if inputs := repositoryInputsForPackage("ruby/unix-history-simulator"); inputs != nil {
		t.Fatalf("nonexistent hyphenated Ruby package has fallback inputs %v, want none", inputs)
	}
	languages := []string{"c", "cpp", "csharp", "dart", "fsharp", "go", "haskell", "java", "kotlin", "lua", "ocaml", "perl", "python", "rust", "swift", "typescript", "wasm"}
	packages := make([]discovery.Package, 0, len(languages)+3)
	all := make(map[string]bool, len(languages))
	for _, language := range languages {
		name := language + "/unix-history-simulator"
		packages = append(packages, discovery.Package{Name: name, Language: language})
		all[name] = true
	}
	elixirPackageName := "elixir/unix_history_simulator"
	packages = append(packages, discovery.Package{Name: elixirPackageName, Language: "elixir"})
	all[elixirPackageName] = true
	rubyPackageName := "ruby/unix_history_simulator"
	packages = append(packages, discovery.Package{Name: rubyPackageName, Language: "ruby"})
	all[rubyPackageName] = true
	packages = append(packages, discovery.Package{Name: "go/adjacent", Language: "go"})

	cases := []struct {
		name string
		path string
		want map[string]bool
	}{
		{"canonical corpus add or edit", historicalUnixFixturePath, all},
		{"replay helper", historicalUnixReplayPath, map[string]bool{
			"c/unix-history-simulator": true, "cpp/unix-history-simulator": true,
			"csharp/unix-history-simulator": true, "fsharp/unix-history-simulator": true,
			"dart/unix-history-simulator":    true,
			"haskell/unix-history-simulator": true, "elixir/unix_history_simulator": true,
			"java/unix-history-simulator": true, "lua/unix-history-simulator": true,
			"ocaml/unix-history-simulator": true, "swift/unix-history-simulator": true,
			"wasm/unix-history-simulator": true,
		}},
		{"shared native driver", historicalUnixBuildNativePath, map[string]bool{
			"c/unix-history-simulator": true, "cpp/unix-history-simulator": true,
			"java/unix-history-simulator": true, "lua/unix-history-simulator": true,
		}},
		{"C adapter", historicalUnixCAdapterPath, map[string]bool{"c/unix-history-simulator": true}},
		{"C++ adapter", historicalUnixCppAdapterPath, map[string]bool{"cpp/unix-history-simulator": true}},
		{"Java adapter", historicalUnixJavaAdapterPath, map[string]bool{"java/unix-history-simulator": true}},
		{"Lua adapter", historicalUnixLuaAdapterPath, map[string]bool{"lua/unix-history-simulator": true}},
		{".NET adapter build driver", historicalUnixBuildDotnetPath, map[string]bool{
			"csharp/unix-history-simulator": true, "fsharp/unix-history-simulator": true,
		}},
		{"C# adapter source", historicalUnixCsharpAdapterPath, map[string]bool{"csharp/unix-history-simulator": true}},
		{"C# adapter project", historicalUnixCsharpProjectPath, map[string]bool{"csharp/unix-history-simulator": true}},
		{"F# adapter source", historicalUnixFsharpAdapterPath, map[string]bool{"fsharp/unix-history-simulator": true}},
		{"F# adapter project", historicalUnixFsharpProjectPath, map[string]bool{"fsharp/unix-history-simulator": true}},
		{"Dart adapter", historicalUnixDartAdapterPath, map[string]bool{"dart/unix-history-simulator": true}},
		{"Kotlin adapter", historicalUnixKotlinAdapterPath, map[string]bool{"kotlin/unix-history-simulator": true}},
		{"Elixir adapter", historicalUnixElixirAdapterPath, map[string]bool{"elixir/unix_history_simulator": true}},
		{"Elixir build and replay driver", historicalUnixElixirBuildPath, map[string]bool{"elixir/unix_history_simulator": true}},
		{"Haskell adapter Cabal file", historicalUnixHaskellCabalPath, map[string]bool{"haskell/unix-history-simulator": true}},
		{"Haskell adapter source", historicalUnixHaskellMainPath, map[string]bool{"haskell/unix-history-simulator": true}},
		{"OCaml/Swift shared build driver", historicalUnixBuildOcamlSwiftPath, map[string]bool{
			"ocaml/unix-history-simulator": true, "swift/unix-history-simulator": true,
		}},
		{"OCaml adapter", historicalUnixOcamlAdapterPath, map[string]bool{"ocaml/unix-history-simulator": true}},
		{"Swift adapter project", historicalUnixSwiftPackagePath, map[string]bool{"swift/unix-history-simulator": true}},
		{"Swift adapter source", historicalUnixSwiftMainPath, map[string]bool{"swift/unix-history-simulator": true}},
		{"WAT fixture adapter", historicalUnixWasmAdapterPath, map[string]bool{"wasm/unix-history-simulator": true}},
		{"WAT component test", historicalUnixWasmComponentPath, map[string]bool{"wasm/unix-history-simulator": true}},
		{"WAT compiler manifest", historicalUnixWasmCompilerRoot + "/Cargo.toml", map[string]bool{"wasm/unix-history-simulator": true}},
		{"WAT compiler lockfile", historicalUnixWasmCompilerRoot + "/Cargo.lock", map[string]bool{"wasm/unix-history-simulator": true}},
		{"WAT compiler source", historicalUnixWasmCompilerRoot + "/src/main.rs", map[string]bool{"wasm/unix-history-simulator": true}},
		{"parser dependency manifest", "code/packages/rust/wasm-wast-parser/Cargo.toml", map[string]bool{"wasm/unix-history-simulator": true}},
		{"parser dependency source", "code/packages/rust/wasm-wast-parser/src/module.rs", map[string]bool{"wasm/unix-history-simulator": true}},
		{"encoder dependency source", "code/packages/rust/wasm-module-encoder/src/lib.rs", map[string]bool{"wasm/unix-history-simulator": true}},
		{"dependency neighboring prefix excluded", "code/packages/rust/wasm-wast-parser/src-neighbor/module.rs", map[string]bool{}},
		{"unrelated Rust crate excluded", "code/packages/rust/wasm-execution/src/lib.rs", map[string]bool{}},
		{"WAT adapter lookalike excluded", historicalUnixWasmAdapterPath + ".bak", map[string]bool{}},
		{"adapter README excluded", "code/specs/fixtures/historical-unix-v1/test-adapters/README.md", map[string]bool{}},
		{"lookalike excluded", historicalUnixFixturePath + ".bak", map[string]bool{}},
		{"unrelated README excluded", "code/packages/go/unix-history-simulator/README.md", map[string]bool{}},
	}
	for _, platform := range []string{"linux", "darwin", "windows"} {
		platformPackages := packagesForPlatform(packages, platform)
		for _, tc := range cases {
			t.Run(platform+"/"+tc.name, func(t *testing.T) {
				got, err := repositoryInputConsumersForChange([]string{tc.path}, platformPackages, "all")
				if err != nil {
					t.Fatal(err)
				}
				if !reflect.DeepEqual(got, tc.want) {
					t.Fatalf("selected %v, want %v", got, tc.want)
				}
			})
		}
	}
	for language, wantConsumer := range map[string]string{
		"csharp": "csharp/unix-history-simulator", "fsharp": "fsharp/unix-history-simulator",
		"dart": "dart/unix-history-simulator", "kotlin": "kotlin/unix-history-simulator",
		"haskell": "haskell/unix-history-simulator", "ocaml": "ocaml/unix-history-simulator",
		"swift": "swift/unix-history-simulator", "elixir": elixirPackageName,
		"wasm": "wasm/unix-history-simulator",
	} {
		for _, tc := range cases {
			want := map[string]bool{}
			if tc.want[wantConsumer] {
				want[wantConsumer] = true
			}
			got, err := repositoryInputConsumersForChange([]string{tc.path}, packages, language)
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Errorf("%s-only %s selected %v, err %v; want %v", language, tc.name, got, err, want)
			}
		}
	}
	// Git's changed-path list reports either side of a rename. The old
	// canonical path still selects all readers when the new path is unrelated.
	got, err := repositoryInputConsumersForChange([]string{historicalUnixFixturePath, "docs/moved-fixture.json"}, packages, "all")
	if err != nil || !reflect.DeepEqual(got, all) {
		t.Fatalf("rename paths selected %v, err %v; want %v", got, err, all)
	}
	for _, language := range languages {
		got, err := repositoryInputConsumersForChange([]string{historicalUnixFixturePath}, packages, language)
		want := map[string]bool{language + "/unix-history-simulator": true}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s-only fixture selection = %v, err %v; want %v", language, got, err, want)
		}
	}
	got, err = repositoryInputConsumersForChange([]string{historicalUnixFixturePath}, packages, "elixir")
	if err != nil || !reflect.DeepEqual(got, map[string]bool{elixirPackageName: true}) {
		t.Errorf("Elixir-only fixture selection = %v, err %v; want %v", got, err, map[string]bool{elixirPackageName: true})
	}
	got, err = repositoryInputConsumersForChange([]string{historicalUnixFixturePath}, packages, "ruby")
	if err != nil || !reflect.DeepEqual(got, map[string]bool{rubyPackageName: true}) {
		t.Errorf("Ruby-only fixture selection = %v, err %v; want %v", got, err, map[string]bool{rubyPackageName: true})
	}
	for _, language := range languages {
		wantInputs := []string{historicalUnixFixturePath}
		switch language {
		case "c":
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixBuildNativePath, historicalUnixCAdapterPath)
		case "cpp":
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixBuildNativePath, historicalUnixCppAdapterPath)
		case "csharp":
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixBuildDotnetPath, historicalUnixCsharpAdapterPath, historicalUnixCsharpProjectPath)
		case "fsharp":
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixBuildDotnetPath, historicalUnixFsharpAdapterPath, historicalUnixFsharpProjectPath)
		case "dart":
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixDartAdapterPath)
		case "kotlin":
			wantInputs = append(wantInputs, historicalUnixKotlinAdapterPath)
		case "java":
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixBuildNativePath, historicalUnixJavaAdapterPath)
		case "lua":
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixBuildNativePath, historicalUnixLuaAdapterPath)
		}
		name := language + "/unix-history-simulator"
		if language == "haskell" {
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixHaskellCabalPath, historicalUnixHaskellMainPath)
		}
		if language == "ocaml" {
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixBuildOcamlSwiftPath, historicalUnixOcamlAdapterPath)
		}
		if language == "swift" {
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixBuildOcamlSwiftPath, historicalUnixSwiftPackagePath, historicalUnixSwiftMainPath)
		}
		if language == "wasm" {
			wantInputs = append(wantInputs, historicalUnixReplayPath, historicalUnixWasmAdapterPath, historicalUnixWasmComponentPath)
			wantInputs = append(wantInputs, historicalUnixWasmCompilerFiles...)
		}
		if got := repositoryInputsForPackage(name); !reflect.DeepEqual(got, wantInputs) {
			t.Errorf("%s hash inputs = %v, want %v", name, got, wantInputs)
		}
	}
	elixirInputs := repositoryInputsForPackage("elixir/unix_history_simulator")
	elixirWant := []string{
		historicalUnixFixturePath, historicalUnixReplayPath,
		historicalUnixElixirBuildPath, historicalUnixElixirAdapterPath,
	}
	if !reflect.DeepEqual(elixirInputs, elixirWant) {
		t.Errorf("Elixir package repository inputs = %v, want %v", elixirInputs, elixirWant)
	}
	rubyInputs := repositoryInputsForPackage(rubyPackageName)
	rubyWant := []string{historicalUnixFixturePath}
	if !reflect.DeepEqual(rubyInputs, rubyWant) {
		t.Errorf("Ruby package repository inputs = %v, want %v", rubyInputs, rubyWant)
	}
}

func TestWasmUnixGuestDeclaresExternalBuildToolchains(t *testing.T) {
	packageRoot := "../../../packages/wasm/unix-history-simulator"
	fronts := make(map[string]string, 2)
	for _, name := range []string{"BUILD", "BUILD_windows"} {
		content, err := os.ReadFile(filepath.Join(packageRoot, name))
		if err != nil {
			t.Fatalf("read WAT package %s: %v", name, err)
		}
		fronts[name] = string(content)
		if strings.Contains(string(content), "npm ") || strings.Contains(string(content), "wat2wasm") {
			t.Errorf("%s still depends on an npm WAT compiler", name)
		}
		if !strings.Contains(string(content), "--locked --offline") || !strings.Contains(string(content), "wat-to-wasm") {
			t.Errorf("%s must use the locked offline Rust helper", name)
		}
		if !strings.Contains(string(content), "wasm-output") || strings.Contains(string(content), "mkdir -p build") {
			t.Errorf("%s must use a case-distinct output directory on every platform", name)
		}
	}
	want := []string{"typescript", "python", "rust"}
	for _, platform := range []string{"linux", "windows"} {
		if got := discovery.ExtraToolchainsForSnapshot(fronts, platform); !reflect.DeepEqual(got, want) {
			t.Errorf("%s WAT BUILD toolchains = %v, want %v", platform, got, want)
		}
	}
}

func TestWasmCompilerSourceInputsAreTreeHashed(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "wasm", "unix-history-simulator")
	if err := os.MkdirAll(filepath.Join(packageRoot, "src"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "src", "unix_history.wat"), []byte("(module)\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range repositoryInputsForPackage("wasm/unix-history-simulator") {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("tracked input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, tree := range repositoryInputTreesForPackage("wasm/unix-history-simulator") {
		if err := os.MkdirAll(filepath.Join(root, filepath.FromSlash(tree)), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{
		Name: "wasm/unix-history-simulator", Language: "wasm", Path: packageRoot,
	}
	hash := func() string {
		t.Helper()
		value, err := hashPackageWithRepositoryInputs(pkg, root, func(pkg discovery.Package) (string, error) {
			return hasher.HashPackage(pkg)
		})
		if err != nil {
			t.Fatalf("hash WAT package: %v", err)
		}
		return value
	}
	before := hash()
	changedSource := filepath.Join(root, "code", "packages", "rust", "wasm-wast-parser", "src", "module.rs")
	if err := os.WriteFile(changedSource, []byte("parser source\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if after := hash(); after == before {
		t.Fatal("editing a local parser source tree did not change the WAT package hash")
	}
}

func TestWasmCompilerInputSelectionFailsClosedAndRejectsLookalikes(t *testing.T) {
	packages := []discovery.Package{
		{Name: "wasm/unix-history-simulator", Language: "wasm"},
		{Name: "wasm/adjacent", Language: "wasm"},
		{Name: "rust/wasm-wast-parser", Language: "rust"},
	}
	accepted := []string{
		historicalUnixWasmCompilerRoot + "/Cargo.toml",
		historicalUnixWasmCompilerRoot + "/src/main.rs",
		"code/packages/rust/wasm-wast-parser/Cargo.toml",
		"code/packages/rust/wasm-wast-parser/src/module.rs",
		"code/packages/rust/wasm-module-encoder/src/lib.rs",
	}
	for _, input := range accepted {
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "wasm")
		if err != nil || !reflect.DeepEqual(selected, map[string]bool{"wasm/unix-history-simulator": true}) {
			t.Errorf("wasm-only %q selected %v, err %v", input, selected, err)
		}
	}
	for _, input := range []string{
		historicalUnixWasmCompilerRoot + "-adjacent/src/main.rs",
		"code/packages/rust/wasm-wast-parser/src-neighbor/module.rs",
		"code/packages/rust/wasm-execution/src/lib.rs",
		"code/packages/rust/wasm-types/README.md",
	} {
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want no external consumers", input, selected, err)
		}
	}
	without := []discovery.Package{packages[1], packages[2]}
	if selected, err := repositoryInputConsumersForChange([]string{accepted[0]}, without, "wasm"); err == nil || len(selected) != 0 {
		t.Fatalf("missing WAT consumer selected %v, err %v; want fail closed", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{accepted[0]}, packages, "rust"); err != nil || len(selected) != 0 {
		t.Fatalf("Rust-only filter selected %v, err %v; want no WASM consumer", selected, err)
	}
}

func TestHistoricalUnixRepositoryInputsHashExactDeclaredFiles(t *testing.T) {
	root := t.TempDir()
	packageNames := []string{
		"c/unix-history-simulator", "cpp/unix-history-simulator", "csharp/unix-history-simulator",
		"dart/unix-history-simulator", "elixir/unix_history_simulator", "fsharp/unix-history-simulator",
		"go/unix-history-simulator", "haskell/unix-history-simulator", "java/unix-history-simulator",
		"kotlin/unix-history-simulator", "lua/unix-history-simulator", "ocaml/unix-history-simulator", "perl/unix-history-simulator",
		"python/unix-history-simulator", "rust/unix-history-simulator",
		"ruby/unix_history_simulator",
		"swift/unix-history-simulator", "typescript/unix-history-simulator", "wasm/unix-history-simulator",
	}
	fixturePath := filepath.Join(root, filepath.FromSlash(historicalUnixFixturePath))
	if err := os.MkdirAll(filepath.Dir(fixturePath), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(fixturePath, []byte("[]\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, name := range packageNames {
		language := strings.SplitN(name, "/", 2)[0]
		packageRoot := filepath.Join(root, "code", "packages", filepath.FromSlash(name))
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "simulator.go"), []byte("package sample\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		inputs := repositoryInputsForPackage(name)
		for _, input := range inputs[1:] {
			path := filepath.Join(root, filepath.FromSlash(input))
			if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(path, []byte("source\n"), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		pkg := discovery.Package{Name: name, Language: language, Path: packageRoot}
		for _, input := range inputs {
			path := filepath.Join(root, filepath.FromSlash(input))
			original, err := os.ReadFile(path)
			if err != nil {
				t.Fatalf("read %s hash input for %s: %v", input, name, err)
			}
			before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
			if err != nil {
				t.Fatalf("hash %s before editing %s: %v", name, input, err)
			}
			if err := os.WriteFile(path, append(original, []byte("changed\n")...), 0o644); err != nil {
				t.Fatal(err)
			}
			after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
			if err != nil {
				t.Fatalf("hash %s after editing %s: %v", name, input, err)
			}
			if before == after {
				t.Errorf("editing declared input %s did not change %s hash", input, name)
			}
			if err := os.WriteFile(path, original, 0o644); err != nil {
				t.Fatal(err)
			}
		}
	}
	// A package input list for a direct adapter consumer contains its exact
	// helper sources, not the entire fixture tree or README.
	cInputs := repositoryInputsForPackage("c/unix-history-simulator")
	want := []string{historicalUnixFixturePath, historicalUnixReplayPath, historicalUnixBuildNativePath, historicalUnixCAdapterPath}
	if !reflect.DeepEqual(cInputs, want) {
		t.Fatalf("C package repository inputs = %v, want %v", cInputs, want)
	}
	for _, test := range []struct {
		language string
		adapter  string
		project  string
	}{
		{"csharp", historicalUnixCsharpAdapterPath, historicalUnixCsharpProjectPath},
		{"fsharp", historicalUnixFsharpAdapterPath, historicalUnixFsharpProjectPath},
	} {
		got := repositoryInputsForPackage(test.language + "/unix-history-simulator")
		want := []string{historicalUnixFixturePath, historicalUnixReplayPath, historicalUnixBuildDotnetPath, test.adapter, test.project}
		if !reflect.DeepEqual(got, want) {
			t.Errorf("%s package repository inputs = %v, want %v", test.language, got, want)
		}
	}
	dartInputs := repositoryInputsForPackage("dart/unix-history-simulator")
	dartWant := []string{historicalUnixFixturePath, historicalUnixReplayPath, historicalUnixDartAdapterPath}
	if !reflect.DeepEqual(dartInputs, dartWant) {
		t.Errorf("Dart package repository inputs = %v, want %v", dartInputs, dartWant)
	}
	kotlinInputs := repositoryInputsForPackage("kotlin/unix-history-simulator")
	kotlinWant := []string{historicalUnixFixturePath, historicalUnixKotlinAdapterPath}
	if !reflect.DeepEqual(kotlinInputs, kotlinWant) {
		t.Errorf("Kotlin package repository inputs = %v, want %v", kotlinInputs, kotlinWant)
	}
	rubyInputs := repositoryInputsForPackage("ruby/unix_history_simulator")
	rubyWant := []string{historicalUnixFixturePath}
	if !reflect.DeepEqual(rubyInputs, rubyWant) {
		t.Fatalf("Ruby package repository inputs = %v, want %v", rubyInputs, rubyWant)
	}
}

func TestRubyHistoricalUnixFixtureHashIsExactAndIsolated(t *testing.T) {
	root := t.TempDir()
	fixturePath := filepath.Join(root, filepath.FromSlash(historicalUnixFixturePath))
	if err := os.MkdirAll(filepath.Dir(fixturePath), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(fixturePath, []byte("[]\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	rubyRoot := filepath.Join(root, "code", "packages", "ruby", "unix_history_simulator")
	if err := os.MkdirAll(rubyRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(rubyRoot, "simulator.rb"), []byte("module Sample; end\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	ruby := discovery.Package{Name: "ruby/unix_history_simulator", Language: "ruby", Path: rubyRoot}
	rubyInputs := repositoryInputsForPackage(ruby.Name)
	if !reflect.DeepEqual(rubyInputs, []string{historicalUnixFixturePath}) {
		t.Fatalf("Ruby repository inputs = %v, want only %s", rubyInputs, historicalUnixFixturePath)
	}
	rubyBefore, err := hasher.HashPackageWithRepositoryInputs(ruby, root, rubyInputs)
	if err != nil {
		t.Fatal(err)
	}
	otherRoot := filepath.Join(root, "code", "packages", "go", "adjacent")
	if err := os.MkdirAll(otherRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(otherRoot, "main.go"), []byte("package adjacent\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	other := discovery.Package{Name: "go/adjacent", Language: "go", Path: otherRoot}
	otherBefore, err := hasher.HashPackageWithRepositoryInputs(other, root, nil)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(fixturePath, []byte("[{\"command\":\"cat /hello\"}]\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	rubyAfter, err := hasher.HashPackageWithRepositoryInputs(ruby, root, rubyInputs)
	if err != nil {
		t.Fatal(err)
	}
	if rubyBefore == rubyAfter {
		t.Fatal("editing file-read.json did not change the Ruby package hash")
	}
	otherAfter, err := hasher.HashPackageWithRepositoryInputs(other, root, nil)
	if err != nil {
		t.Fatal(err)
	}
	if otherBefore != otherAfter {
		t.Fatal("editing file-read.json changed an unrelated package hash")
	}
}

func TestOSArchitectureFixtureRoutesGoTypescriptAndPythonConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "typescript/os-architecture-simulator", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
		{Name: "go/os-architecture-simulator", Language: "go"},
		{Name: "python/os-architecture-simulator", Language: "python"},
		{Name: "typescript/adjacent", Language: "typescript"},
	}
	tsInputs := []string{
		osArchitectureProfilesPath, osArchitectureVerifyPath,
		osMachineBoardsPath, osMachineVerifyPath,
		osMachineRiscvPath, osMachineRiscvVerifyPath,
	}
	for _, changed := range tsInputs {
		tsWant := map[string]bool{"typescript/os-architecture-simulator": true}
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		want := map[string]bool{"typescript/os-architecture-simulator": true}
		if changed == osArchitectureProfilesPath {
			want["go/os-architecture-simulator"] = true
			want["python/os-architecture-simulator"] = true
			want["typescript/programs/unix-history-simulator"] = true
			tsWant["typescript/programs/unix-history-simulator"] = true
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s selected %v, err %v; want %v", changed, got, err, want)
		}
		got, err = repositoryInputConsumersForChange([]string{changed}, packages, "typescript")
		if err != nil || !reflect.DeepEqual(got, tsWant) {
			t.Errorf("typescript-only %s selected %v, err %v; want %v", changed, got, err, tsWant)
		}
		got, err = repositoryInputConsumersForChange([]string{changed}, packages, "go")
		goWant := map[string]bool{}
		if changed == osArchitectureProfilesPath {
			goWant["go/os-architecture-simulator"] = true
		}
		if err != nil || !reflect.DeepEqual(got, goWant) {
			t.Errorf("go-only %s selected %v, err %v; want %v", changed, got, err, goWant)
		}
	}
	for _, changed := range []string{osArchitectureGoConformancePath, osArchitectureGoConformancePath + ".bak"} {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		want := map[string]bool{}
		if changed == osArchitectureGoConformancePath {
			want["go/os-architecture-simulator"] = true
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("Go verifier path %s selected %v, err %v; want %v", changed, got, err, want)
		}
		got, err = repositoryInputConsumersForChange([]string{changed}, packages, "typescript")
		if err != nil || len(got) != 0 {
			t.Errorf("Go verifier path %s selected TypeScript consumers %v, err %v", changed, got, err)
		}
	}
	for _, unrelated := range []string{
		"code/specs/fixtures/os-architecture-v1",
		osArchitectureProfilesPath + ".bak",
		"code/specs/fixtures/os-architecture-v1/README.md",
		"code/specs/fixtures/os-machine-v1/boards.json/child",
		"code/specs/fixtures/os-machine-v1/verify_boards.mjs.bak",
		osMachineRiscvPath + ".bak",
		"code/specs/fixtures/os-machine-v1/verify_riscv.test.ts.bak",
		"code/specs/fixtures/os-machine-v1/README.md",
	} {
		got, err := repositoryInputConsumersForChange([]string{unrelated}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("unrelated path %q selected %v, err %v; want none", unrelated, got, err)
		}
	}
	// Git reports the removed side of a rename alongside the new path. The
	// old exact fixture still selects this consumer even when the new name is
	// outside the fixture tree.
	for _, renamedInput := range []string{osArchitectureProfilesPath, osMachineRiscvPath} {
		got, err := repositoryInputConsumersForChange([]string{renamedInput, "docs/renamed-fixture.json"}, packages, "all")
		want := map[string]bool{"typescript/os-architecture-simulator": true}
		if renamedInput == osArchitectureProfilesPath {
			want["go/os-architecture-simulator"] = true
			want["python/os-architecture-simulator"] = true
			want["typescript/programs/unix-history-simulator"] = true
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("rename paths for %s selected %v, err %v; want %v", renamedInput, got, err, want)
		}
	}
	if got := repositoryInputsForPackage("typescript/os-architecture-simulator"); !reflect.DeepEqual(got, tsInputs) {
		t.Fatalf("TypeScript package hash inputs = %v, want exactly %v", got, tsInputs)
	}
	wantWorkbench := []string{riscvD05InputPath, goRiscvTopologyInputPath, osArchitectureProfilesPath, riscvD05TypeScriptAdapterPath}
	if got := repositoryInputsForPackage("typescript/programs/unix-history-simulator"); !reflect.DeepEqual(got, wantWorkbench) {
		t.Fatalf("HOS03 workbench cache inputs = %v, want exact D05+D07+profiles+existing verifier union %v", got, wantWorkbench)
	}
	goInputs := []string{
		osArchitectureProfilesPath, osArchitectureGoConformancePath,
		virtualIOFixturePath, virtualIOGoReplayPath,
	}
	if got := repositoryInputsForPackage("go/os-architecture-simulator"); !reflect.DeepEqual(got, goInputs) {
		t.Fatalf("Go package hash inputs = %v, want exactly %v", got, goInputs)
	}
}

func TestPythonOSArchitectureFixtureRoutesOnlyItsExactConsumer(t *testing.T) {
	packages := []discovery.Package{
		{Name: "typescript/os-architecture-simulator", Language: "typescript"},
		{Name: "go/os-architecture-simulator", Language: "go"},
		{Name: "python/os-architecture-simulator", Language: "python"},
		{Name: "python/adjacent", Language: "python"},
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
	}
	pythonPackage := "python/os-architecture-simulator"
	pythonInputs := []string{osArchitectureProfilesPath, osArchitecturePythonVerifyPath}
	for _, changed := range []string{osArchitectureProfilesPath, osArchitecturePythonVerifyPath} {
		want := map[string]bool{pythonPackage: true}
		if changed == osArchitectureProfilesPath {
			want["go/os-architecture-simulator"] = true
			want["typescript/os-architecture-simulator"] = true
			want["typescript/programs/unix-history-simulator"] = true
		}
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s selected %v, err %v; want %v", changed, got, err, want)
		}
		got, err = repositoryInputConsumersForChange([]string{changed}, packages, "python")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{pythonPackage: true}) {
			t.Errorf("Python-only %s selected %v, err %v", changed, got, err)
		}
		for _, language := range []string{"go", "typescript", "rust"} {
			got, err = repositoryInputConsumersForChange([]string{changed}, packages, language)
			languageWant := map[string]bool{}
			if changed == osArchitectureProfilesPath && language == "go" {
				languageWant["go/os-architecture-simulator"] = true
			}
			if changed == osArchitectureProfilesPath && language == "typescript" {
				languageWant["typescript/os-architecture-simulator"] = true
				languageWant["typescript/programs/unix-history-simulator"] = true
			}
			if err != nil || !reflect.DeepEqual(got, languageWant) {
				t.Errorf("%s-only %s selected %v, err %v; want %v", language, changed, got, err, languageWant)
			}
		}
	}
	for changed, want := range map[string]map[string]bool{
		osArchitectureGoConformancePath: {"go/os-architecture-simulator": true},
		osArchitectureVerifyPath:        {"typescript/os-architecture-simulator": true},
	} {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("non-Python verifier %s selected %v, err %v; want %v", changed, got, err, want)
		}
	}
	for _, changed := range []string{
		"code/specs/fixtures/os-architecture-v1",
		"code/specs/fixtures/os-architecture-v1/README.md",
		osArchitectureProfilesPath + ".bak",
		osArchitecturePythonVerifyPath + ".bak",
		"code/specs/fixtures/os-architecture-v1/test-adapters/python",
		"code/specs/fixtures/os-architecture-v1x/profiles.json",
	} {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("lookalike %s selected %v, err %v; want none", changed, got, err)
		}
	}
	got, err := repositoryInputConsumersForChange([]string{osArchitectureProfilesPath, "docs/renamed-profiles.json"}, packages, "all")
	want := map[string]bool{
		"go/os-architecture-simulator":               true,
		"typescript/os-architecture-simulator":       true,
		"typescript/programs/unix-history-simulator": true,
		pythonPackage: true,
	}
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Errorf("profile rename selected %v, err %v; want %v", got, err, want)
	}
	if got := repositoryInputsForPackage(pythonPackage); !reflect.DeepEqual(got, pythonInputs) {
		t.Fatalf("Python cache inputs = %v, want exactly %v", got, pythonInputs)
	}
	if got := repositoryInputsForPackage("python/adjacent"); len(got) != 0 {
		t.Fatalf("unrelated Python cache inputs = %v, want none", got)
	}

	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "python", "os-architecture-simulator")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "pyproject.toml"), []byte("[project]\nname = 'os-architecture-simulator'\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range pythonInputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: pythonPackage, Language: "python", Path: packageRoot}
	for _, input := range pythonInputs {
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, pythonInputs)
		if err != nil {
			t.Fatalf("hash before editing %s: %v", input, err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, pythonInputs)
		if err != nil {
			t.Fatalf("hash after editing %s: %v", input, err)
		}
		if before == after {
			t.Errorf("editing declared Python input %s did not change package hash", input)
		}
	}
}

func TestGoRiscvD05FixtureRoutesOnlyItsExactConsumerAndInputs(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
		{Name: "go/os-architecture-simulator", Language: "go"},
		{Name: "ruby/unix_history_simulator", Language: "ruby"},
		{Name: "rust/wasm-leb128", Language: "rust"},
	}
	for _, changed := range goRiscvD05FixturePaths {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		wantAll := map[string]bool{"go/riscv-simulator": true}
		if changed == goRiscvD05FixtureInputPath {
			wantAll["rust/riscv-simulator"] = true
			wantAll["typescript/riscv-core-adapter"] = true
			wantAll["typescript/programs/unix-history-simulator"] = true
		}
		if err != nil || !reflect.DeepEqual(got, wantAll) {
			t.Errorf("%s selected %v, err %v; want %v", changed, got, err, wantAll)
		}
		wantGo := map[string]bool{"go/riscv-simulator": true}
		got, err = repositoryInputConsumersForChange([]string{changed}, packages, "go")
		if err != nil || !reflect.DeepEqual(got, wantGo) {
			t.Errorf("Go-only %s selected %v, err %v; want %v", changed, got, err, wantGo)
		}
		wantRust := map[string]bool{}
		if changed == goRiscvD05FixtureInputPath {
			wantRust["rust/riscv-simulator"] = true
		}
		got, err = repositoryInputConsumersForChange([]string{changed}, packages, "rust")
		if err != nil || !reflect.DeepEqual(got, wantRust) {
			t.Errorf("Rust-only %s selected %v, err %v; want %v", changed, got, err, wantRust)
		}
		wantTypeScript := map[string]bool{}
		if changed == goRiscvD05FixtureInputPath {
			wantTypeScript["typescript/riscv-core-adapter"] = true
			wantTypeScript["typescript/programs/unix-history-simulator"] = true
		}
		got, err = repositoryInputConsumersForChange([]string{changed}, packages, "typescript")
		if err != nil || !reflect.DeepEqual(got, wantTypeScript) {
			t.Errorf("TypeScript-only %s selected %v, err %v; want %v", changed, got, err, wantTypeScript)
		}
		got, err = repositoryInputConsumersForChange([]string{changed}, packages, "ruby")
		if err != nil || len(got) != 0 {
			t.Errorf("Ruby-only %s selected %v, err %v; want none", changed, got, err)
		}
	}
	for _, unrelated := range []string{
		"code/specs/fixtures/go-riscv-d05-v1",
		"code/specs/fixtures/go-riscv-d05-v1/README.md",
		"code/specs/fixtures/go-riscv-d05-v1/schema.json",
		goRiscvD05FixtureInputPath + ".bak",
		goRiscvD05FixtureTracePath + ".bak",
		goRiscvD05FixtureAdapterPath + ".bak",
		"code/specs/fixtures/go-riscv-d05-v1/test-adapters/rust/main.go",
		"code/specs/fixtures/go-riscv-d05-v1/input.json/child",
	} {
		got, err := repositoryInputConsumersForChange([]string{unrelated}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("unrelated path %q selected %v, err %v; want none", unrelated, got, err)
		}
	}
	got, err := repositoryInputConsumersForChange([]string{goRiscvD05FixtureInputPath, "docs/renamed-input.json"}, packages, "all")
	if want := map[string]bool{
		"go/riscv-simulator": true, "rust/riscv-simulator": true,
		"typescript/riscv-core-adapter":              true,
		"typescript/programs/unix-history-simulator": true,
	}; err != nil || !reflect.DeepEqual(got, want) {
		t.Errorf("rename away selected %v, err %v; want %v", got, err, want)
	}
	if got, err := repositoryInputConsumersForChange([]string{"docs/renamed-input.json"}, packages, "all"); err != nil || len(got) != 0 {
		t.Errorf("new non-fixture name selected %v, err %v; want none", got, err)
	}
	wantInputs := append(append(append(append([]string(nil), goRiscvD05FixturePaths...), goRiscvDmemReadyPackagePaths...), goRiscvTopologyFixturePaths...), rv32iBranchDepthGoPaths...)
	if got := repositoryInputsForPackage("go/riscv-simulator"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("Go RISC-V package hash inputs = %v, want exact D05+D-MEM+D07+D08 inputs %v", got, wantInputs)
	}
}

func TestGoRiscvDmemReadyFixtureRoutesExactInputsAndCache(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "go/os-architecture-simulator", Language: "go"},
		{Name: "typescript/os-architecture-simulator", Language: "typescript"},
		{Name: "ruby/unix_history_simulator", Language: "ruby"},
	}
	wantGo := map[string]bool{"go/riscv-simulator": true}
	for _, platform := range []string{"linux", "darwin", "windows"} {
		platformPackages := packagesForPlatform(packages, platform)
		for _, changed := range goRiscvDmemReadyFixturePaths {
			wantAll := map[string]bool{"go/riscv-simulator": true}
			if changed == goRiscvDmemReadyInputPath || changed == goRiscvDmemReadyOraclePath {
				wantAll["rust/riscv-simulator"] = true
			}
			got, err := repositoryInputConsumersForChange([]string{changed}, platformPackages, "all")
			if err != nil || !reflect.DeepEqual(got, wantAll) {
				t.Errorf("%s %s selected %v, err %v; want %v", platform, changed, got, err, wantAll)
			}
			got, err = repositoryInputConsumersForChange([]string{changed}, platformPackages, "go")
			if err != nil || !reflect.DeepEqual(got, wantGo) {
				t.Errorf("Go-only %s %s selected %v, err %v; want %v", platform, changed, got, err, wantGo)
			}
			got, err = repositoryInputConsumersForChange([]string{changed}, platformPackages, "ruby")
			if err != nil || len(got) != 0 {
				t.Errorf("Ruby-only %s %s selected %v, err %v; want none", platform, changed, got, err)
			}
		}
	}
	for _, unrelated := range []string{
		"code/specs/fixtures/go-riscv-dmem-ready-v1",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/README.md",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/input.schema.json",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/expected_oracle.schema.json",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/expected_trace.schema.json",
		goRiscvDmemReadyInputPath + ".bak",
		goRiscvDmemReadyAdapterPath + ".bak",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/test-adapters/rust/main.go",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/input.json/child",
		"code/specs/fixtures/go-riscv-d05-v1/schema.json",
		"code/specs/fixtures/go-riscv-d05-v1/README.md",
	} {
		if isGoRiscvDmemReadyFixtureInput(unrelated) {
			t.Errorf("D-MEM selector accepted unrelated path %q", unrelated)
		}
		if got, err := repositoryInputConsumersForChange([]string{unrelated}, packages, "all"); err != nil || len(got) != 0 {
			t.Errorf("unrelated path %q selected %v, err %v; want none", unrelated, got, err)
		}
	}
	if isGoRiscvDmemReadyFixtureInput(goRiscvD05FixtureAdapterPath) {
		t.Error("D-MEM selector must not claim the D05 adapter, which has its own row")
	}
	for _, renamed := range goRiscvDmemReadyFixturePaths {
		wantRename := map[string]bool{"go/riscv-simulator": true}
		if renamed == goRiscvDmemReadyInputPath || renamed == goRiscvDmemReadyOraclePath {
			wantRename["rust/riscv-simulator"] = true
		}
		got, err := repositoryInputConsumersForChange([]string{renamed, "docs/renamed-fixture.json"}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, wantRename) {
			t.Errorf("rename removal side %s selected %v, err %v; want %v", renamed, got, err, wantRename)
		}
	}
	if got, err := repositoryInputConsumersForChange([]string{"docs/renamed-fixture.json"}, packages, "all"); err != nil || len(got) != 0 {
		t.Errorf("rename destination selected %v, err %v; want none", got, err)
	}
	if got, err := repositoryInputConsumersForChange([]string{goRiscvDmemReadyInputPath}, packages[1:], "all"); err == nil || len(got) != 0 {
		t.Errorf("missing Go RISC-V consumer selected %v, err %v; want fail-closed no selection", got, err)
	}
	wantInputs := append(append(append(append([]string(nil), goRiscvD05FixturePaths...), goRiscvDmemReadyPackagePaths...), goRiscvTopologyFixturePaths...), rv32iBranchDepthGoPaths...)
	if got := repositoryInputsForPackage("go/riscv-simulator"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("Go RISC-V package hash inputs = %v, want exact D05+D-MEM+D07+D08 union %v", got, wantInputs)
	}
	seen := map[string]bool{}
	for _, input := range wantInputs {
		if seen[input] {
			t.Fatalf("duplicate package hash input %q", input)
		}
		seen[input] = true
	}
}

func TestGoRiscvTopologyFixtureRoutesExactFilesAndCacheInputs(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
		{Name: "go/os-architecture-simulator", Language: "go"},
	}
	for _, platform := range []string{"linux", "darwin", "windows"} {
		platformPackages := packagesForPlatform(packages, platform)
		for _, changed := range goRiscvTopologyFixturePaths {
			wantAll := map[string]bool{"go/riscv-simulator": true}
			tsWant := map[string]bool{}
			rustWant := map[string]bool{}
			if changed == goRiscvTopologyInputPath {
				wantAll["rust/riscv-simulator"] = true
				rustWant["rust/riscv-simulator"] = true
				wantAll["typescript/riscv-core-adapter"] = true
				wantAll["typescript/programs/unix-history-simulator"] = true
				tsWant["typescript/riscv-core-adapter"] = true
				tsWant["typescript/programs/unix-history-simulator"] = true
			}
			for language, want := range map[string]map[string]bool{
				"all":        wantAll,
				"go":         {"go/riscv-simulator": true},
				"rust":       rustWant,
				"typescript": tsWant,
			} {
				got, err := repositoryInputConsumersForChange([]string{changed}, platformPackages, language)
				if err != nil || !reflect.DeepEqual(got, want) {
					t.Errorf("%s/%s %s selected %v, err %v; want %v", platform, language, changed, got, err, want)
				}
			}
			got, err := repositoryInputConsumersForChange([]string{changed, "docs/renamed-topology-input.json"}, platformPackages, "all")
			if err != nil || !reflect.DeepEqual(got, wantAll) {
				t.Errorf("rename removal for %s selected %v, err %v; want %v", changed, got, err, wantAll)
			}
		}
	}
	if got, err := repositoryInputConsumersForChange([]string{"docs/renamed-topology-input.json"}, packages, "all"); err != nil || len(got) != 0 {
		t.Errorf("rename destination selected %v, err %v; want none", got, err)
	}
	for _, unrelated := range []string{
		"code/specs/fixtures/rv32i-topology-v1",
		"code/specs/fixtures/rv32i-topology-v1/README.md",
		"code/specs/fixtures/rv32i-topology-v1/schema.json",
		goRiscvTopologyInputPath + ".bak",
		goRiscvTopologyAdapterPath + ".bak",
		"code/specs/fixtures/rv32i-topology-v1/input.json/child",
	} {
		if isGoRiscvTopologyFixtureInput(unrelated) {
			t.Errorf("topology selector accepted unrelated path %q", unrelated)
		}
		if got, err := repositoryInputConsumersForChange([]string{unrelated}, packages, "all"); err != nil || len(got) != 0 {
			t.Errorf("unrelated path %q selected %v, err %v; want none", unrelated, got, err)
		}
	}
	if got, err := repositoryInputConsumersForChange([]string{goRiscvTopologyInputPath}, packages[1:], "all"); err == nil || len(got) != 0 {
		t.Errorf("missing Go RISC-V consumer selected %v, err %v; want fail-closed no selection", got, err)
	}
	wantInputs := append(append(append(append([]string(nil), goRiscvD05FixturePaths...), goRiscvDmemReadyPackagePaths...), goRiscvTopologyFixturePaths...), rv32iBranchDepthGoPaths...)
	if got := repositoryInputsForPackage("go/riscv-simulator"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("Go RISC-V package cache inputs = %v, want exact D05+D-MEM+D07+D08 union %v", got, wantInputs)
	}
}

func TestTypeScriptD07WorkbenchInputHasExactConsumerAndCacheScope(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
		{Name: "typescript/unix-history-simulator", Language: "typescript"},
	}
	wantAll := map[string]bool{
		"go/riscv-simulator":                         true,
		"rust/riscv-simulator":                       true,
		"typescript/riscv-core-adapter":              true,
		"typescript/programs/unix-history-simulator": true,
	}
	wantTypeScript := map[string]bool{
		"typescript/riscv-core-adapter":              true,
		"typescript/programs/unix-history-simulator": true,
	}
	for language, want := range map[string]map[string]bool{
		"all":        wantAll,
		"go":         {"go/riscv-simulator": true},
		"typescript": wantTypeScript,
		"rust":       {"rust/riscv-simulator": true},
	} {
		got, err := repositoryInputConsumersForChange([]string{goRiscvTopologyInputPath}, packages, language)
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s D07 input selected %v, err %v; want %v", language, got, err, want)
		}
	}
	adapterOnly, err := repositoryInputConsumersForChange(
		[]string{rv32iTopologyTypeScriptAdapterPath}, packages, "typescript",
	)
	if err != nil || !reflect.DeepEqual(adapterOnly, map[string]bool{"typescript/riscv-core-adapter": true}) {
		t.Errorf("D07 TypeScript verifier selected %v, err %v; want adapter only", adapterOnly, err)
	}
	for _, unrelated := range []string{
		goRiscvTopologyInputPath + ".bak",
		"code/specs/fixtures/rv32i-topology-v1/schema.json",
		"code/specs/fixtures/rv32i-topology-v1/README.md",
		"code/specs/fixtures/rv32i-topology-v1/input.json/child",
		rv32iTopologyTypeScriptAdapterPath + ".bak",
		"code/specs/fixtures/rv32i-topology-v1/test-adapters/typescript/other.test.ts",
	} {
		got, err := repositoryInputConsumersForChange([]string{unrelated}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("unrelated D07 path %q selected %v, err %v; want none", unrelated, got, err)
		}
	}
	goOnly, err := repositoryInputConsumersForChange([]string{goRiscvTopologyAdapterPath}, packages, "all")
	if err != nil || !reflect.DeepEqual(goOnly, map[string]bool{"go/riscv-simulator": true}) {
		t.Errorf("Go-only D07 adapter selected %v, err %v; want Go simulator only", goOnly, err)
	}
	withoutAdapter := []discovery.Package{
		packages[0], packages[1], packages[3], packages[4],
	}
	if _, err := repositoryInputConsumersForChange([]string{goRiscvTopologyInputPath}, withoutAdapter, "typescript"); err == nil {
		t.Fatal("missing TypeScript D07 adapter consumer must fail closed")
	}
	wantWorkbench := []string{riscvD05InputPath, goRiscvTopologyInputPath, osArchitectureProfilesPath, riscvD05TypeScriptAdapterPath}
	if got := repositoryInputsForPackage("typescript/programs/unix-history-simulator"); !reflect.DeepEqual(got, wantWorkbench) {
		t.Fatalf("workbench cache inputs = %v; want exact D05+D07+HOS03 profiles+existing verifier union %v", got, wantWorkbench)
	}
	wantAdapter := []string{
		riscvD05InputPath, riscvD05TypeScriptAdapterPath,
		goRiscvTopologyInputPath, rv32iTopologyTypeScriptAdapterPath,
	}
	if got := repositoryInputsForPackage("typescript/riscv-core-adapter"); !reflect.DeepEqual(got, wantAdapter) {
		t.Fatalf("adapter cache inputs = %v; want exact D05+D07 set %v", got, wantAdapter)
	}
}

func TestGoRV32IBranchDepthFixtureRoutesExactInputsAndCache(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "go/core", Language: "go"},
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
		{Name: "ruby/unix_history_simulator", Language: "ruby"},
	}
	want := map[string]bool{"go/riscv-simulator": true}
	for _, platform := range []string{"linux", "darwin", "windows"} {
		platformPackages := packagesForPlatform(packages, platform)
		for _, changed := range rv32iBranchDepthGoPaths {
			got, err := repositoryInputConsumersForChange([]string{changed}, platformPackages, "all")
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Errorf("%s %s selected %v, err %v; want %v", platform, changed, got, err, want)
			}
			got, err = repositoryInputConsumersForChange([]string{changed}, platformPackages, "go")
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Errorf("Go-only %s %s selected %v, err %v; want %v", platform, changed, got, err, want)
			}
			for _, language := range []string{"rust", "typescript", "ruby"} {
				got, err = repositoryInputConsumersForChange([]string{changed}, platformPackages, language)
				if err != nil || len(got) != 0 {
					t.Errorf("%s-only %s %s selected %v, err %v; want none", language, platform, changed, got, err)
				}
			}
		}
	}
	for _, unrelated := range []string{
		"code/specs/fixtures/rv32i-branch-depth-v1",
		"code/specs/fixtures/rv32i-branch-depth-v1/README.md",
		"code/specs/fixtures/rv32i-branch-depth-v1/schema.json",
		rv32iBranchDepthInputPath + ".bak",
		rv32iBranchDepthGoAdapterPath + ".bak",
		"code/specs/fixtures/rv32i-branch-depth-v1/test-adapters/rust/main.go",
		rv32iBranchDepthInputPath + "/child",
	} {
		if isGoRV32IBranchDepthInput(unrelated) {
			t.Errorf("D08 Go selector accepted unrelated path %q", unrelated)
		}
		if got, err := repositoryInputConsumersForChange([]string{unrelated}, packages, "all"); err != nil || len(got) != 0 {
			t.Errorf("unrelated path %q selected %v, err %v; want none", unrelated, got, err)
		}
	}
	for _, removed := range rv32iBranchDepthGoPaths {
		got, err := repositoryInputConsumersForChange([]string{removed, "docs/renamed-input.json"}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("rename removal side %s selected %v, err %v; want %v", removed, got, err, want)
		}
	}
	if got, err := repositoryInputConsumersForChange([]string{"docs/renamed-input.json"}, packages, "all"); err != nil || len(got) != 0 {
		t.Errorf("rename destination selected %v, err %v; want none", got, err)
	}
	if got, err := repositoryInputConsumersForChange([]string{rv32iBranchDepthInputPath}, packages[1:], "all"); err == nil || len(got) != 0 {
		t.Errorf("missing Go RISC-V consumer selected %v, err %v; want fail-closed no selection", got, err)
	}
	wantInputs := append(append(append(append([]string(nil), goRiscvD05FixturePaths...), goRiscvDmemReadyPackagePaths...), goRiscvTopologyFixturePaths...), rv32iBranchDepthGoPaths...)
	if got := repositoryInputsForPackage("go/riscv-simulator"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("Go RISC-V hash inputs = %v, want exact D05+D-MEM+D07+D08 inputs %v", got, wantInputs)
	}
	seen := map[string]bool{}
	for _, input := range wantInputs {
		if seen[input] {
			t.Fatalf("duplicate Go RISC-V package input %q", input)
		}
		seen[input] = true
	}
}

func TestGoRiscvPipelineRepositoryInputsHashEveryExactFile(t *testing.T) {
	root := t.TempDir()
	inputs := repositoryInputsForPackage("go/riscv-simulator")
	packageRoot := filepath.Join(root, "code", "packages", "go", "riscv-simulator")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "simulator.go"), []byte("package simulator\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "go/riscv-simulator", Language: "go", Path: packageRoot}
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatalf("hash before editing %s: %v", input, err)
		}
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatalf("hash after editing %s: %v", input, err)
		}
		if before == after {
			t.Errorf("editing declared Go RISC-V input %s did not change package hash", input)
		}
	}
}

func TestGoRiscvPipelineBuildFrontsRunAllExternalReplays(t *testing.T) {
	root := findRepoRoot("")
	packageRoot := filepath.Join(root, "code", "packages", "go", "riscv-simulator")
	wants := []string{
		"go run ../../../specs/fixtures/go-riscv-d05-v1/test-adapters/go/main.go",
		"go run ../../../specs/fixtures/go-riscv-dmem-ready-v1/test-adapters/go/main.go",
		"go run ../../../specs/fixtures/rv32i-topology-v1/test-adapters/go/main.go",
		"go run ../../../specs/fixtures/rv32i-branch-depth-v1/test-adapters/go/main.go",
	}
	for _, platform := range []string{"linux", "darwin", "windows"} {
		buildFile := discovery.GetBuildFileForPlatform(packageRoot, platform)
		if buildFile == "" {
			t.Fatalf("no Go RISC-V BUILD front for %s", platform)
		}
		content, err := os.ReadFile(buildFile)
		if err != nil {
			t.Fatalf("read %s build front: %v", platform, err)
		}
		found := make(map[string]bool, len(wants))
		for _, line := range strings.Split(string(content), "\n") {
			line = strings.TrimSpace(line)
			for _, want := range wants {
				if line == want {
					found[want] = true
				}
			}
		}
		for _, want := range wants {
			if !found[want] {
				t.Errorf("%s build front %s does not run %q", platform, buildFile, want)
			}
		}
	}
}

func TestOSArchitectureRepositoryInputsHashEveryExactFile(t *testing.T) {
	root := t.TempDir()
	inputs := repositoryInputsForPackage("typescript/os-architecture-simulator")
	packageRoot := filepath.Join(root, "code", "packages", "typescript", "os-architecture-simulator")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "index.ts"), []byte("export {}\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "typescript/os-architecture-simulator", Language: "typescript", Path: packageRoot}
	for _, input := range inputs {
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatalf("hash before editing %s: %v", input, err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatalf("hash after editing %s: %v", input, err)
		}
		if before == after {
			t.Errorf("editing declared input %s did not change package hash", input)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
}

func TestGoOSArchitectureRepositoryInputsHashEveryExactFile(t *testing.T) {
	root := t.TempDir()
	inputs := repositoryInputsForPackage("go/os-architecture-simulator")
	packageRoot := filepath.Join(root, "code", "packages", "go", "os-architecture-simulator")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "core.go"), []byte("package simulator\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "go/os-architecture-simulator", Language: "go", Path: packageRoot}
	for _, input := range inputs {
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatalf("hash before editing %s: %v", input, err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatalf("hash after editing %s: %v", input, err)
		}
		if before == after {
			t.Errorf("editing declared Go input %s did not change package hash", input)
		}
	}
}

func TestRustD05InputSelectsOnlyRustSimulatorAndHashesExactInput(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
	}
	for _, tc := range []struct {
		language string
		want     map[string]bool
	}{
		{"all", map[string]bool{
			"go/riscv-simulator": true, "rust/riscv-simulator": true,
			"typescript/riscv-core-adapter":              true,
			"typescript/programs/unix-history-simulator": true,
		}},
		{"rust", map[string]bool{"rust/riscv-simulator": true}},
		{"go", map[string]bool{"go/riscv-simulator": true}},
		{"typescript", map[string]bool{
			"typescript/riscv-core-adapter":              true,
			"typescript/programs/unix-history-simulator": true,
		}},
	} {
		got, err := repositoryInputConsumersForChange([]string{goRiscvD05FixtureInputPath}, packages, tc.language)
		if err != nil || !reflect.DeepEqual(got, tc.want) {
			t.Errorf("D05 input under %s selected %v, err %v; want %v", tc.language, got, err, tc.want)
		}
	}
	for _, lookalike := range []string{
		"code/specs/fixtures/go-riscv-d05-v1",
		goRiscvD05FixtureInputPath + ".bak",
		"code/specs/fixtures/go-riscv-d05-v1/expected_trace.json",
		"code/specs/fixtures/go-riscv-d05-v1/test-adapters/go/main.go",
		"code/specs/fixtures/go-riscv-d05-v1/test-adapters/typescript/adapter.test.ts",
		"code/specs/fixtures/go-riscv-d05-v1/other.json",
	} {
		if isRustRiscvD05Input(lookalike) {
			t.Errorf("Rust D05 selector accepted unrelated path %q", lookalike)
		}
		got, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		want := map[string]bool{}
		if lookalike == "code/specs/fixtures/go-riscv-d05-v1/expected_trace.json" ||
			lookalike == "code/specs/fixtures/go-riscv-d05-v1/test-adapters/go/main.go" {
			want = map[string]bool{"go/riscv-simulator": true}
		}
		if lookalike == "code/specs/fixtures/go-riscv-d05-v1/test-adapters/typescript/adapter.test.ts" {
			want = map[string]bool{
				"typescript/riscv-core-adapter":              true,
				"typescript/programs/unix-history-simulator": true,
			}
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("unrelated Rust D05 path %q selected %v, err %v; want %v", lookalike, got, err, want)
		}
	}
	wantInputs := []string{goRiscvD05FixtureInputPath}
	wantInputs = append(wantInputs, rustRiscvDmemReadyPaths...)
	wantInputs = append(wantInputs, goRiscvTopologyInputPath)
	if got := repositoryInputsForPackage("rust/riscv-simulator"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("Rust cache inputs = %v; want exact D05 + D-MEM + D07 inputs %v", got, wantInputs)
	}

	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "riscv-simulator")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "Cargo.toml"), []byte("[package]\nname='riscv-simulator'\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, inputPath := range wantInputs {
		input := filepath.Join(root, filepath.FromSlash(inputPath))
		if err := os.MkdirAll(filepath.Dir(input), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(input, []byte("initial input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/riscv-simulator", Language: "rust", Path: packageRoot}
	inputs := repositoryInputsForPackage(pkg.Name)
	for _, inputPath := range inputs {
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		input := filepath.Join(root, filepath.FromSlash(inputPath))
		if err := os.WriteFile(input, []byte("changed input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before == after {
			t.Fatalf("editing declared Rust input %s did not change package hash", inputPath)
		}
		if err := os.WriteFile(input, []byte("initial input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, unread := range []string{goRiscvDmemReadyTracePath, goRiscvDmemReadyAdapterPath} {
		path := filepath.Join(root, filepath.FromSlash(unread))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("Go-only verifier input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("changed Go-only input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before != after {
			t.Fatalf("unread Go-only input %s changed Rust RISC-V package hash", unread)
		}
	}
}

func TestRustD05RouteMatchesPhysicalPackageAndBothBuildFronts(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("..", "..", "..", ".."))
	if err != nil {
		t.Fatal(err)
	}
	packages, err := discovery.DiscoverPackages(filepath.Join(root, "code", "packages", "rust"))
	if err != nil {
		t.Fatal(err)
	}
	var pkg *discovery.Package
	for i := range packages {
		if packages[i].Name == "rust/riscv-simulator" {
			pkg = &packages[i]
			break
		}
	}
	if pkg == nil {
		t.Fatal("physical rust/riscv-simulator package was not discovered")
	}
	for _, platform := range []string{"linux", "windows"} {
		got, err := repositoryInputConsumersForChange([]string{goRiscvD05FixtureInputPath}, []discovery.Package{*pkg}, "rust")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"rust/riscv-simulator": true}) {
			t.Fatalf("%s route selected %v, err %v", platform, got, err)
		}
		build := discovery.GetBuildFileForPlatform(pkg.Path, platform)
		contents, err := os.ReadFile(build)
		if err != nil {
			t.Fatalf("read %s BUILD front %s: %v", platform, build, err)
		}
		if !strings.Contains(string(contents), "cargo test -p riscv-simulator") {
			t.Errorf("%s BUILD front does not run the routed package: %s", platform, build)
		}
		selectedRoots, _, err := selectPackageRoots([]string{goRiscvD05FixtureInputPath}, nil, packages, root, platform, "rust")
		if err != nil {
			t.Fatalf("%s ordinary package selection: %v", platform, err)
		}
		if len(selectedRoots) != 0 {
			t.Errorf("%s fixture-only change unexpectedly selected ordinary roots: %v", platform, selectedRoots)
		}
	}
	if got, err := repositoryInputConsumersForChange([]string{goRiscvD05FixtureInputPath}, packages, "rust"); err != nil || !reflect.DeepEqual(got, map[string]bool{"rust/riscv-simulator": true}) {
		t.Errorf("physical Rust-only route selected %v, err %v", got, err)
	}
}

func TestRustD07TopologyFixtureSelectsExactNativeAndSharedConsumers(t *testing.T) {
	root := findRepoRoot("")
	packages, err := discovery.DiscoverPackages(filepath.Join(root, "code", "packages", "rust"))
	if err != nil {
		t.Fatalf("discover Rust packages: %v", err)
	}
	var rustPackage *discovery.Package
	for i := range packages {
		if packages[i].Name == "rust/riscv-simulator" {
			rustPackage = &packages[i]
			break
		}
	}
	if rustPackage == nil {
		t.Fatal("physical rust/riscv-simulator package was not discovered")
	}
	contents, err := os.ReadFile(filepath.Join(root, filepath.FromSlash(goRiscvTopologyInputPath)))
	if err != nil {
		t.Fatalf("read canonical D07 input: %v", err)
	}
	digest := sha256.Sum256(contents)
	if got := hex.EncodeToString(digest[:]); got != "b7505044a95610ebbd0f07482b9e4bb267f0c14f0bcf65a840963102cb3e6b22" {
		t.Fatalf("canonical D07 input SHA-256 = %s", got)
	}

	consumers := []discovery.Package{
		*rustPackage,
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
	}
	wantAll := map[string]bool{
		"go/riscv-simulator": true, "rust/riscv-simulator": true,
		"typescript/riscv-core-adapter":              true,
		"typescript/programs/unix-history-simulator": true,
	}
	for language, want := range map[string]map[string]bool{
		"all":        wantAll,
		"go":         {"go/riscv-simulator": true},
		"rust":       {"rust/riscv-simulator": true},
		"typescript": {"typescript/riscv-core-adapter": true, "typescript/programs/unix-history-simulator": true},
	} {
		got, err := repositoryInputConsumersForChange([]string{goRiscvTopologyInputPath}, consumers, language)
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s D07 route selected %v, err %v; want %v", language, got, err, want)
		}
	}
	for _, tc := range []struct {
		name string
		want []string
	}{
		{"rust/riscv-simulator", []string{goRiscvD05FixtureInputPath, goRiscvDmemReadyInputPath, goRiscvDmemReadyOraclePath, goRiscvTopologyInputPath}},
		{"typescript/riscv-core-adapter", []string{riscvD05InputPath, riscvD05TypeScriptAdapterPath, goRiscvTopologyInputPath, rv32iTopologyTypeScriptAdapterPath}},
		{"typescript/programs/unix-history-simulator", []string{riscvD05InputPath, goRiscvTopologyInputPath, osArchitectureProfilesPath, riscvD05TypeScriptAdapterPath}},
	} {
		if got := repositoryInputsForPackage(tc.name); !reflect.DeepEqual(got, tc.want) {
			t.Errorf("%s exact hashed inputs = %v; want %v", tc.name, got, tc.want)
		}
	}
	wantGoInputs := append(append(append(append([]string(nil), goRiscvD05FixturePaths...), goRiscvDmemReadyPackagePaths...), goRiscvTopologyFixturePaths...), rv32iBranchDepthGoPaths...)
	if got := repositoryInputsForPackage("go/riscv-simulator"); !reflect.DeepEqual(got, wantGoInputs) {
		t.Errorf("Go D05/D-MEM/D07/D08 input union changed: %v", got)
	}
	if got := repositoryInputsForPackage("rust/riscv-simulator"); !reflect.DeepEqual(got, []string{goRiscvD05FixtureInputPath, goRiscvDmemReadyInputPath, goRiscvDmemReadyOraclePath, goRiscvTopologyInputPath}) {
		t.Errorf("Rust D05/D-MEM/D07 input union = %v", got)
	}
	for _, unrelated := range []string{
		goRiscvTopologyInputPath + ".bak",
		"code/specs/fixtures/rv32i-topology-v1/schema.json",
		"code/specs/fixtures/rv32i-topology-v1/README.md",
		"code/specs/fixtures/rv32i-topology-v1/input.json/child",
		goRiscvTopologyAdapterPath,
	} {
		got, err := repositoryInputConsumersForChange([]string{unrelated}, consumers, "rust")
		if err != nil || len(got) != 0 {
			t.Errorf("Rust D07 near miss %q selected %v, err %v", unrelated, got, err)
		}
	}
	for _, platform := range []string{"linux", "windows"} {
		build := discovery.GetBuildFileForPlatform(rustPackage.Path, platform)
		if build == "" {
			t.Fatalf("no Rust BUILD front for %s", platform)
		}
		contents, err := os.ReadFile(build)
		if err != nil {
			t.Fatalf("read %s: %v", build, err)
		}
		if !strings.Contains(string(contents), "cargo test -p riscv-simulator") {
			t.Errorf("%s BUILD front does not build the routed package", platform)
		}
	}
}

func TestRustDmemReadyFixtureRoutesExactInputAndOracle(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
		{Name: "ruby/unix_history_simulator", Language: "ruby"},
	}
	for _, platform := range []string{"linux", "darwin", "windows"} {
		platformPackages := packagesForPlatform(packages, platform)
		for _, changed := range rustRiscvDmemReadyPaths {
			for language, want := range map[string]map[string]bool{
				"all":        {"go/riscv-simulator": true, "rust/riscv-simulator": true},
				"rust":       {"rust/riscv-simulator": true},
				"go":         {"go/riscv-simulator": true},
				"typescript": {},
				"ruby":       {},
			} {
				got, err := repositoryInputConsumersForChange([]string{changed}, platformPackages, language)
				if err != nil || !reflect.DeepEqual(got, want) {
					t.Errorf("%s %s %s selected %v, err %v; want %v", platform, language, changed, got, err, want)
				}
			}
		}
		for _, goOnly := range []string{goRiscvDmemReadyTracePath, goRiscvDmemReadyAdapterPath} {
			got, err := repositoryInputConsumersForChange([]string{goOnly}, platformPackages, "all")
			if err != nil || !reflect.DeepEqual(got, map[string]bool{"go/riscv-simulator": true}) {
				t.Errorf("%s Go-only input %s selected %v, err %v", platform, goOnly, got, err)
			}
			got, err = repositoryInputConsumersForChange([]string{goOnly}, platformPackages, "rust")
			if err != nil || len(got) != 0 {
				t.Errorf("%s Rust route claimed Go-only input %s: %v, %v", platform, goOnly, got, err)
			}
		}
	}

	for _, unrelated := range []string{
		"code/specs/fixtures/go-riscv-dmem-ready-v1",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/README.md",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/input.schema.json",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/expected_oracle.schema.json",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/expected_trace.json",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/test-adapters/go/main.go",
		goRiscvDmemReadyInputPath + ".bak",
		goRiscvDmemReadyOraclePath + ".bak",
		"code/specs/fixtures/go-riscv-dmem-ready-v1/input.json/child",
		goRiscvD05FixtureInputPath,
	} {
		if isRustRiscvDmemReadyInput(unrelated) {
			t.Errorf("Rust D-MEM selector accepted unrelated path %q", unrelated)
		}
	}

	for _, removed := range rustRiscvDmemReadyPaths {
		got, err := repositoryInputConsumersForChange([]string{removed, "docs/renamed-dmem.json"}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"go/riscv-simulator": true, "rust/riscv-simulator": true}) {
			t.Errorf("rename removal %s selected %v, err %v", removed, got, err)
		}
	}
	if got, err := repositoryInputConsumersForChange([]string{"docs/renamed-dmem.json"}, packages, "all"); err != nil || len(got) != 0 {
		t.Errorf("rename destination selected %v, err %v; want none", got, err)
	}
	if got, err := repositoryInputConsumersForChange([]string{goRiscvDmemReadyInputPath}, packages[:1], "all"); err == nil || len(got) != 0 {
		t.Errorf("missing Rust D-MEM consumer selected %v, err %v; want fail closed", got, err)
	}
	want := append([]string{goRiscvD05FixtureInputPath}, rustRiscvDmemReadyPaths...)
	want = append(want, goRiscvTopologyInputPath)
	if got := repositoryInputsForPackage("rust/riscv-simulator"); !reflect.DeepEqual(got, want) {
		t.Fatalf("Rust RISC-V cache inputs %v; want exact %v", got, want)
	}
	seen := map[string]bool{}
	for _, input := range want {
		if seen[input] {
			t.Fatalf("duplicate Rust repository input %q", input)
		}
		seen[input] = true
	}
}

func TestRustDmemReadyRouteMatchesPhysicalPackageAndBuildFronts(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("..", "..", "..", ".."))
	if err != nil {
		t.Fatal(err)
	}
	packages, err := discovery.DiscoverPackages(filepath.Join(root, "code", "packages", "rust"))
	if err != nil {
		t.Fatal(err)
	}
	var pkg *discovery.Package
	for i := range packages {
		if packages[i].Name == "rust/riscv-simulator" {
			pkg = &packages[i]
			break
		}
	}
	if pkg == nil {
		t.Fatal("physical rust/riscv-simulator package was not discovered")
	}
	for _, platform := range []string{"linux", "darwin", "windows"} {
		if _, err := os.Stat(discovery.GetBuildFileForPlatform(pkg.Path, platform)); err != nil {
			t.Fatalf("missing %s BUILD front: %v", platform, err)
		}
		got, err := repositoryInputConsumersForChange(rustRiscvDmemReadyPaths, packagesForPlatform([]discovery.Package{*pkg}, platform), "rust")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"rust/riscv-simulator": true}) {
			t.Fatalf("physical %s route selected %v, err %v", platform, got, err)
		}
	}
}

func TestFenwickContractSelectsDartAndPythonConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "dart/fenwick-tree", Language: "dart"},
		{Name: "python/fenwick-tree", Language: "python"},
	}
	cases := map[string]bool{
		"code/specs/DT06-fenwick-tree.md":                           true,
		"code/specs/fixtures/fenwick-tree-v1/cases.json":            true,
		"code/specs/fixtures/fenwick-tree-v1/schema.json":           true,
		"code/specs/fixtures/fenwick-tree-v1/README.md":             true,
		"code/specs/fixtures/fenwick-tree-v1/validate.py":           true,
		"code/specs/DT06-fenwick-tree.md.bak":                       false,
		"code/specs/fixtures/fenwick-tree-v10/cases.json":           false,
		"code/specs/fixtures/fenwick-tree-v1x/cases.json":           false,
		"code/specs/fixtures/fenwick-tree-v1":                       false,
		"code/specs/fixtures/fenwick-tree-v1/cases.json.backup":     true,
		"code/specs/DT06-fenwick-tree-extra.md":                     false,
		"code/specs/fixtures/fenwick-tree-v1/../fenwick-tree-v10/x": false,
	}
	for path, want := range cases {
		if got := isFenwickTreeContractInput(path); got != want {
			t.Errorf("isFenwickTreeContractInput(%q) = %v, want %v", path, got, want)
		}
		selected, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		wantSelected := map[string]bool{}
		if want {
			wantSelected["dart/fenwick-tree"] = true
			wantSelected["python/fenwick-tree"] = true
		}
		if !reflect.DeepEqual(selected, wantSelected) {
			t.Errorf("change %q selects %v, want %v", path, selected, wantSelected)
		}
	}

	for language, want := range map[string]map[string]bool{
		"dart":   {"dart/fenwick-tree": true},
		"python": {"python/fenwick-tree": true},
	} {
		selected, err := repositoryInputConsumersForChange(
			[]string{"code/specs/fixtures/fenwick-tree-v1/cases.json"}, packages, language,
		)
		if err != nil {
			t.Fatalf("language %s: %v", language, err)
		}
		if !reflect.DeepEqual(selected, want) {
			t.Errorf("language %s selects %v, want %v", language, selected, want)
		}
	}

	missingPython := packages[:1]
	if _, err := repositoryInputConsumersForChange(
		[]string{"code/specs/fixtures/fenwick-tree-v1/cases.json"}, missingPython, "all",
	); err == nil || !strings.Contains(err.Error(), `repository input consumer "python/fenwick-tree"`) {
		t.Errorf("missing Python consumer error = %v", err)
	}
	if selected, err := repositoryInputConsumersForChange(
		[]string{"code/specs/fixtures/fenwick-tree-v1/cases.json"}, missingPython, "dart",
	); err != nil || !reflect.DeepEqual(selected, map[string]bool{"dart/fenwick-tree": true}) {
		t.Errorf("Dart-only selection with Python absent = %v, %v", selected, err)
	}
}

func TestHashFunctionsV1SelectsOnlyRustAndDartPublicConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/hash-functions", Language: "rust"},
		{Name: "dart/hash-functions", Language: "dart"},
		{Name: "rust/hash-analysis", Language: "rust"},
		{Name: "dart/hash-analysis", Language: "dart"},
		{Name: "python/hash-functions", Language: "python"},
	}
	accepted := []string{
		"code/specs/DT17-hash-functions.md",
		"code/specs/DT17b-hash-functions-dart-profile.md",
		"code/specs/fixtures/hash-functions-v1/cases.json",
		"code/specs/fixtures/hash-functions-v1/schema.json",
		"code/specs/fixtures/hash-functions-v1/oracle.py",
		"code/specs/fixtures/hash-functions-v1/generate.py",
	}
	for _, changed := range accepted {
		if !isDt17HashFunctionsInput(changed) {
			t.Errorf("isDt17HashFunctionsInput(%q) = false, want true", changed)
		}
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		want := map[string]bool{"rust/hash-functions": true, "dart/hash-functions": true}
		if !reflect.DeepEqual(got, want) {
			t.Errorf("consumers for %q = %v, want %v", changed, got, want)
		}
	}
	for _, changed := range []string{
		"code/specs/DT17-hash-functions.md.bak",
		"code/specs/DT17b-hash-functions-dart-profile.md.extra",
		"code/specs/DT17c-hash-functions.md",
		"code/specs/fixtures/hash-functions-v10/cases.json",
		"code/specs/fixtures/hash-functions-v1x/cases.json",
		"code/specs/fixtures/hash-functions-v1",
		"docs/code/specs/fixtures/hash-functions-v1/cases.json",
		`code\specs\fixtures\hash-functions-v1\cases.json`,
		"code/specs/fixtures/hash-functions-v1/../hash-functions-v10/cases.json",
	} {
		if isDt17HashFunctionsInput(changed) {
			t.Errorf("isDt17HashFunctionsInput(%q) = true, want false", changed)
		}
	}
	for language, want := range map[string]map[string]bool{
		"rust": {"rust/hash-functions": true},
		"dart": {"dart/hash-functions": true},
	} {
		got, err := repositoryInputConsumersForChange([]string{accepted[0]}, packages, language)
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(got, want) {
			t.Errorf("%s selector returned %v, want %v", language, got, want)
		}
	}
}

func TestHashFunctionsV1GraphExportsExactRepositoryInputs(t *testing.T) {
	root := t.TempDir()
	packages := []discovery.Package{
		{Name: "rust/hash-functions", Language: "rust", Path: filepath.Join(root, "code", "packages", "rust", "hash-functions")},
		{Name: "dart/hash-functions", Language: "dart", Path: filepath.Join(root, "code", "packages", "dart", "hash-functions")},
	}
	for _, pkg := range packages {
		if err := os.MkdirAll(pkg.Path, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	// The export keys the Rust crate on the document its bindings name (#22593).
	bindings := filepath.Join(packages[0].Path, "evidence.bindings")
	if err := os.WriteFile(bindings, []byte("spec code/specs/hash-functions.warrant\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	graph, err := buildKilnLegacyGraph(packages, root)
	if err != nil {
		t.Fatal(err)
	}
	dt17 := []string{
		"code/specs/DT17-hash-functions.md",
		"code/specs/DT17b-hash-functions-dart-profile.md",
		"code/specs/fixtures/hash-functions-v1",
	}
	// The Rust crate also checks its committed evidence against its own Warrant spec
	// (CV2-F13, warrantEvidenceRow); the Dart package does not read that spec.
	wants := map[string][]string{
		"rust/hash-functions": append(append([]string{}, dt17...), "code/specs/hash-functions.warrant"),
		"dart/hash-functions": dt17,
	}
	for _, name := range []string{"rust/hash-functions", "dart/hash-functions"} {
		want := wants[name]
		var found *kilnLegacyPackage
		for i := range graph.Packages {
			if graph.Packages[i].Name == name {
				found = &graph.Packages[i]
				break
			}
		}
		if found == nil {
			t.Fatalf("graph omitted %s", name)
		}
		if !reflect.DeepEqual(found.RepoInputs, want) {
			t.Errorf("%s repo_inputs = %v, want %v", name, found.RepoInputs, want)
		}
	}
}

func TestHashMapV1SelectsSwiftAndDartPublicConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "swift/hash-map", Language: "swift"},
		{Name: "dart/hash-map", Language: "dart"},
		{Name: "swift/hash-functions", Language: "swift"},
	}
	accepted := []string{
		"code/specs/DT18-hash-map.md",
		"code/specs/DT18-hash-map-dart-profile.md",
		"code/specs/fixtures/hash-map-v1/cases.json",
		"code/specs/fixtures/hash-map-v1/schema.json",
		"code/specs/fixtures/hash-map-v1/oracle.py",
	}
	for _, changed := range accepted {
		if !isDt18HashMapInput(changed) {
			t.Errorf("isDt18HashMapInput(%q) = false, want true", changed)
		}
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		if want := map[string]bool{"swift/hash-map": true, "dart/hash-map": true}; !reflect.DeepEqual(got, want) {
			t.Errorf("consumers for %q = %v, want %v", changed, got, want)
		}
	}
	for _, changed := range []string{
		"code/specs/DT18-hash-map.md.bak",
		"code/specs/DT18-hash-map-dart-profile.md.extra",
		"code/specs/DT18x-hash-map.md",
		"code/specs/fixtures/hash-map-v10/cases.json",
		"code/specs/fixtures/hash-map-v1x/cases.json",
		"code/specs/fixtures/hash-map-v1",
		"code/specs/fixtures/hash-map-v1/cases.json.backup",
		"code/specs/fixtures/hash-map-v1/../hash-map-v10/cases.json",
	} {
		if changed == "code/specs/fixtures/hash-map-v1/cases.json.backup" {
			if !isDt18HashMapInput(changed) {
				t.Errorf("fixture-tree input %q was not selected", changed)
			}
			continue
		}
		if isDt18HashMapInput(changed) {
			t.Errorf("isDt18HashMapInput(%q) = true, want false", changed)
		}
	}
	for language, want := range map[string]map[string]bool{
		"swift": {"swift/hash-map": true},
		"dart":  {"dart/hash-map": true},
	} {
		got, err := repositoryInputConsumersForChange([]string{accepted[0]}, packages, language)
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(got, want) {
			t.Errorf("%s selector returned %v, want %v", language, got, want)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{accepted[2]}, packages[1:], "all"); err == nil || !strings.Contains(err.Error(), `repository input consumer "swift/hash-map"`) {
		t.Errorf("missing Swift consumer error = %v", err)
	}
}

func TestHashMapV1GraphExportsExactRepositoryInput(t *testing.T) {
	root := t.TempDir()
	pkg := discovery.Package{Name: "swift/hash-map", Language: "swift", Path: filepath.Join(root, "code", "packages", "swift", "hash-map")}
	if err := os.MkdirAll(pkg.Path, 0o755); err != nil {
		t.Fatal(err)
	}
	graph, err := buildKilnLegacyGraph([]discovery.Package{pkg}, root)
	if err != nil {
		t.Fatal(err)
	}
	for _, node := range graph.Packages {
		if node.Name != pkg.Name {
			continue
		}
		want := []string{"code/specs/DT18-hash-map-dart-profile.md", "code/specs/DT18-hash-map.md", "code/specs/fixtures/hash-map-v1"}
		if !reflect.DeepEqual(node.RepoInputs, want) {
			t.Fatalf("repo_inputs = %v, want %v", node.RepoInputs, want)
		}
		return
	}
	t.Fatal("graph omitted swift/hash-map")
}

func TestDiscoveredSwiftHashMapExportsDT18RepositoryInputs(t *testing.T) {
	root := findRepoRoot("")
	packageRoot := filepath.Join(root, "code", "packages", "swift", "hash-map")
	packages, err := discovery.DiscoverPackages(packageRoot)
	if err != nil {
		t.Fatalf("discover actual Swift hash-map package: %v", err)
	}
	if len(packages) != 1 || packages[0].Name != "swift/hash-map" {
		t.Fatalf("discovered packages = %#v, want actual swift/hash-map package", packages)
	}
	graph, err := buildKilnLegacyGraph(packages, root)
	if err != nil {
		t.Fatalf("export actual Swift hash-map graph node: %v", err)
	}
	for _, node := range graph.Packages {
		if node.Name != "swift/hash-map" {
			continue
		}
		want := []string{"code/specs/DT18-hash-map-dart-profile.md", "code/specs/DT18-hash-map.md", "code/specs/fixtures/hash-map-v1"}
		if !reflect.DeepEqual(node.RepoInputs, want) {
			t.Fatalf("actual swift/hash-map repo_inputs = %v, want %v", node.RepoInputs, want)
		}
		return
	}
	t.Fatal("graph omitted discovered swift/hash-map package")
}

func TestDiscoveredDartHashMapExportsDT18RepositoryInputs(t *testing.T) {
	root := findRepoRoot("")
	packageRoot := filepath.Join(root, "code", "packages", "dart", "hash-map")
	packages, err := discovery.DiscoverPackages(packageRoot)
	if err != nil {
		t.Fatalf("discover actual Dart hash-map package: %v", err)
	}
	if len(packages) != 1 || packages[0].Name != "dart/hash-map" {
		t.Fatalf("discovered packages = %#v, want actual dart/hash-map package", packages)
	}
	graph, err := buildKilnLegacyGraph(packages, root)
	if err != nil {
		t.Fatalf("export actual Dart hash-map graph node: %v", err)
	}
	for _, node := range graph.Packages {
		if node.Name != "dart/hash-map" {
			continue
		}
		want := []string{"code/specs/DT18-hash-map-dart-profile.md", "code/specs/DT18-hash-map.md", "code/specs/fixtures/hash-map-v1"}
		if !reflect.DeepEqual(node.RepoInputs, want) {
			t.Fatalf("actual dart/hash-map repo_inputs = %v, want %v", node.RepoInputs, want)
		}
		return
	}
	t.Fatal("graph omitted discovered dart/hash-map package")
}

func TestVer04pDomainDiagnosticSelectsWarrantGrammar(t *testing.T) {
	packages := []discovery.Package{{Name: "rust/warrant-grammar", Language: "rust"}}
	cases := map[string]bool{
		"code/specs/VER04p-warrant-floats.md":                true,
		"code/scripts/ver04p_domain_witnesses.py":            true,
		"code/scripts/tests/test_ver04p_domain_witnesses.py": true,
		"code/specs/VER04p-warrant-floats.md.bak":            false,
		"code/scripts/tests/test_other_domain_witnesses.py":  false,
		"code/specs/AUDIO-WORKSTATION-BACKLOG.md":            false,
	}
	for path, want := range cases {
		if got := isWarrantGrammarInput(path); got != want {
			t.Errorf("isWarrantGrammarInput(%q) = %v, want %v", path, got, want)
		}
		got, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		wantConsumers := map[string]bool{}
		if want {
			wantConsumers["rust/warrant-grammar"] = true
		}
		if !reflect.DeepEqual(got, wantConsumers) {
			t.Errorf("change %q selects %v, want %v", path, got, wantConsumers)
		}
	}
}

// mosaicGuardWorld writes a miniature repository with the real dependency
// shape: the guard crate depends on the manifest crate, the artifact builder
// depends on the guard, and a Mosaic app depends on the toolkit through its
// mosaic-package.toml.
func mosaicGuardWorld(t *testing.T) (string, []discovery.Package) {
	t.Helper()
	root := t.TempDir()
	files := map[string]string{
		"code/packages/rust/mosaic-package-manifest/Cargo.toml": "[package]\nname = \"mosaic-package-manifest\"\n",
		"code/packages/rust/mosaic-package-resolver/Cargo.toml": "[package]\nname = \"mosaic-package-resolver\"\n\n[dependencies]\n" +
			"mosaic-package-manifest = { path = \"../mosaic-package-manifest\" }\n",
		"code/packages/rust/mosaic-package-artifact-builder/Cargo.toml": "[package]\nname = \"mosaic-package-artifact-builder\"\n\n[dependencies]\n" +
			"mosaic-package-resolver = { path = \"../mosaic-package-resolver\" }\n",
		"code/packages/rust/mosaic-warrant-gate/Cargo.toml": "[package]\nname = \"mosaic-warrant-gate\"\n\n[dependencies]\n" +
			"mosaic-package-manifest = { path = \"../mosaic-package-manifest\" }\n",
		"code/packages/mosaic/mosaic-pkg-toolkit/mosaic-package.toml": "[package]\nname = \"mosaic-pkg-toolkit\"\nversion = \"0.16.0\"\n",
		"code/programs/mosaic/task-app/mosaic-package.toml":           "[package]\nname = \"task-app\"\n\n[dependencies]\nmosaic-pkg-toolkit = \"0.16.0\"\n",
	}
	packages := []discovery.Package{
		{Name: "rust/mosaic-package-manifest", Path: filepath.Join(root, "code/packages/rust/mosaic-package-manifest"), Language: "rust"},
		{Name: "rust/mosaic-package-resolver", Path: filepath.Join(root, "code/packages/rust/mosaic-package-resolver"), Language: "rust"},
		{Name: "rust/mosaic-package-artifact-builder", Path: filepath.Join(root, "code/packages/rust/mosaic-package-artifact-builder"), Language: "rust"},
		{Name: "rust/mosaic-warrant-gate", Path: filepath.Join(root, "code/packages/rust/mosaic-warrant-gate"), Language: "rust"},
		{Name: "mosaic/mosaic-pkg-toolkit", Path: filepath.Join(root, "code/packages/mosaic/mosaic-pkg-toolkit"), Language: "mosaic"},
		{Name: "mosaic/programs/task-app", Path: filepath.Join(root, "code/programs/mosaic/task-app"), Language: "mosaic"},
	}
	for rel, content := range files {
		abs := filepath.Join(root, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(abs), 0755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(abs, []byte(content), 0644); err != nil {
			t.Fatal(err)
		}
	}
	for _, pkg := range packages {
		for _, front := range []string{"BUILD", "BUILD_windows"} {
			if err := os.WriteFile(filepath.Join(pkg.Path, front), []byte("cargo test\n"), 0644); err != nil {
				t.Fatal(err)
			}
		}
	}
	return root, packages
}

// TestRepositoryInputConsumersPlan drives emitBuildPlan for the three
// changes the CI gap was about, plus a control, and pins the per-platform
// affected set CI shards consume. The artifact builder is the canary: it
// depends on the guard, so it must appear only when the guard's own code
// changed, never merely because a Mosaic source did.
func TestRepositoryInputConsumersPlan(t *testing.T) {
	root, packages := mosaicGuardWorld(t)
	graph, err := resolver.ResolveDependencies(packages)
	if err != nil {
		t.Fatal(err)
	}

	cases := []struct {
		name    string
		changed []string
		want    []string
	}{
		{
			name:    "toolkit version bump: dependents and the guard, not the guard's dependents",
			changed: []string{"code/packages/mosaic/mosaic-pkg-toolkit/mosaic-package.toml"},
			want: []string{
				"mosaic/mosaic-pkg-toolkit", "mosaic/programs/task-app",
				"rust/mosaic-package-manifest", "rust/mosaic-package-resolver",
				"rust/mosaic-warrant-gate",
			},
		},
		{
			name:    "app layout edit: the app, its prerequisites, and the guard",
			changed: []string{"code/programs/mosaic/task-app/src/TaskApp.mll"},
			want: []string{
				"mosaic/mosaic-pkg-toolkit", "mosaic/programs/task-app",
				"rust/mosaic-package-manifest", "rust/mosaic-package-resolver",
			},
		},
		{
			name:    "control: a non-source file in a Mosaic package does not select the guard",
			changed: []string{"code/packages/mosaic/mosaic-pkg-toolkit/README.md"},
			want:    []string{"mosaic/mosaic-pkg-toolkit", "mosaic/programs/task-app"},
		},
		{
			name:    "control: a guard code change still reaches its dependents",
			changed: []string{"code/packages/rust/mosaic-package-resolver/src/lib.rs"},
			want: []string{
				"rust/mosaic-package-artifact-builder", "rust/mosaic-package-manifest",
				"rust/mosaic-package-resolver",
			},
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			// The top-level set, computed the way run() computes it.
			changed, err := changedPackageRootsForPlatform(tc.changed, packages, root, "linux")
			if err != nil {
				t.Fatal(err)
			}
			consumers, err := repositoryInputConsumersForChange(tc.changed, packages, "all")
			if err != nil {
				t.Fatal(err)
			}
			affected := withRepositoryInputConsumers(graph, affectedForGraph(graph, changed, nil, false), consumers)
			if got := affectedListFromSet(affected); !reflect.DeepEqual(got, tc.want) {
				t.Fatalf("top-level affected = %v, want %v", got, tc.want)
			}

			out := filepath.Join(root, "plan.json")
			if code := emitBuildPlan(packages, graph, affected, changed, tc.changed, false, nil, "origin/main", root, out, false, 0, false, "", "all"); code != 0 {
				t.Fatalf("emitBuildPlan exit %d", code)
			}
			data, err := os.ReadFile(out)
			if err != nil {
				t.Fatal(err)
			}
			var p plan.BuildPlan
			if err := json.Unmarshal(data, &p); err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(p.AffectedPackages, tc.want) {
				t.Fatalf("plan affected = %v, want %v", p.AffectedPackages, tc.want)
			}
			for _, platform := range []string{"linux", "darwin", "windows"} {
				if got := p.StateForPlatform(platform).AffectedPackages; !reflect.DeepEqual(got, tc.want) {
					t.Fatalf("%s affected = %v, want %v", platform, got, tc.want)
				}
			}
			if !p.LanguagesNeeded["rust"] && consumers["rust/mosaic-package-resolver"] {
				t.Fatalf("selecting the guard must request the Rust toolchain: %v", p.LanguagesNeeded)
			}
		})
	}

	// Force and hash-fallback (nil) sets mean "everything" and stay nil.
	if got := withRepositoryInputConsumers(graph, nil, map[string]bool{"rust/mosaic-package-resolver": true}); got != nil {
		t.Fatalf("nil affected set must stay nil, got %v", got)
	}

	// A plan for a Mosaic change without the guard package fails closed.
	withoutGuard := []discovery.Package{packages[0], packages[2], packages[3], packages[4]}
	g, err := resolver.ResolveDependencies(withoutGuard)
	if err != nil {
		t.Fatal(err)
	}
	mll := []string{"code/programs/mosaic/task-app/src/TaskApp.mll"}
	if code := emitBuildPlan(withoutGuard, g, map[string]bool{}, map[string]bool{}, mll, false, nil, "origin/main", root, filepath.Join(root, "missing.json"), false, 0, false, "", "all"); code == 0 {
		t.Fatal("a plan was written although the guard consumer is missing")
	}
	if _, err := os.Stat(filepath.Join(root, "missing.json")); !os.IsNotExist(err) {
		t.Fatal("a failed plan created its output file")
	}
}

func TestFixedPointInputConsumersSelectExactRustReaders(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/fixed-point", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/game-clock", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/warrant-ir", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
	}
	for _, input := range fixedPointInputPaths {
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "rust")
		want := map[string]bool{"rust/fixed-point": true}
		switch input {
		case ".cargo/config.toml", "code/packages/rust/.cargo/config.toml", "code/packages/rust/Cargo.toml", "code/packages/rust/Cargo.lock":
			want["rust/board-vm-bluetooth"] = true
			want["rust/game-clock"] = true
			want["rust/ca-assurance-report"] = true
			want["rust/warrant-ir"] = true
			if input == "code/packages/rust/Cargo.lock" {
				want["rust/board-vm-ir"] = true
			}
			if input == "code/packages/rust/.cargo/config.toml" {
				want["rust/board-vm-client"] = true
			}
		case "code/specs/fixed-point.warrant":
			want["rust/ca-assurance-report"] = true
			want["rust/warrant-ir"] = true
			want["rust/warrant-grammar"] = true
		}
		if err != nil || !reflect.DeepEqual(selected, want) {
			t.Fatalf("Rust input %s selected %v, err %v; want %v", input, selected, err, want)
		}
	}
	for _, consumerName := range []string{"rust/ca-assurance-report", "rust/warrant-ir"} {
		var found bool
		for _, consumer := range repositoryInputConsumers {
			if consumer.name != consumerName {
				continue
			}
			found = true
			for _, treePath := range consumer.treePaths {
				if !containsString(consumer.paths, treePath) || !consumer.matches(treePath+"/new-file.rs") {
					t.Errorf("%s tree registration %q is not covered by its exact selector/export paths", consumerName, treePath)
				}
			}
		}
		if !found {
			t.Errorf("missing fixed-point tree consumer %s", consumerName)
		}
	}
	for _, tc := range []struct {
		input string
		want  map[string]bool
	}{
		{"code/packages/rust/fixed-point/src/lib.rs", map[string]bool{"rust/ca-assurance-report": true, "rust/warrant-ir": true}},
		{"code/packages/rust/fixed-point/evidence/proof-manifest.json", map[string]bool{"rust/ca-assurance-report": true}},
		{"code/packages/rust/fixed-point/evidence.bindings", map[string]bool{"rust/ca-assurance-report": true, "rust/warrant-grammar": true, "rust/warrant-ir": true}},
		{"code/packages/rust/fixed-point/Cargo.toml", map[string]bool{"rust/ca-assurance-report": true, "rust/warrant-ir": true}},
	} {
		selected, err := repositoryInputConsumersForChange([]string{tc.input}, packages, "rust")
		if err != nil || !reflect.DeepEqual(selected, tc.want) {
			t.Fatalf("fixed-point verifier input %s selected %v, err %v; want %v", tc.input, selected, err, tc.want)
		}
	}
	if !sort.StringsAreSorted(fixedPointInputPaths) {
		t.Fatalf("fixed-point inputs are not byte-sorted: %v", fixedPointInputPaths)
	}
	for _, path := range []string{".cargo/config.toml.bak", "code/packages/rust/Cargo.lock.bak", "code/packages/rust/fixed-point/../../Cargo.toml", "code/specs/fixtures/fixed-point-q16-v10/cases.json", "code/specs/fixed-point.warrant.bak"} {
		if isFixedPointInput(path) {
			t.Errorf("fixed-point selector accepted lookalike %q", path)
		}
	}
}

func TestFixedPointBindingsSelectGoVerifierForAllLanguages(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/fixed-point", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/warrant-ir", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "go/programs/build-tool", Language: "go"},
	}
	got, err := repositoryInputConsumersForChange(
		[]string{"code/packages/rust/fixed-point/evidence.bindings"}, packages, "all",
	)
	want := map[string]bool{
		"rust/ca-assurance-report": true,
		"rust/warrant-grammar":     true,
		"rust/warrant-ir":          true,
		"go/programs/build-tool":   true,
	}
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("all-language fixed-point bindings selection = %v, err %v; want %v", got, err, want)
	}
	gotRust, err := repositoryInputConsumersForChange(
		[]string{"code/packages/rust/fixed-point/evidence.bindings"}, packages, "rust",
	)
	wantRust := map[string]bool{
		"rust/ca-assurance-report": true,
		"rust/warrant-grammar":     true,
		"rust/warrant-ir":          true,
	}
	if err != nil || !reflect.DeepEqual(gotRust, wantRust) {
		t.Fatalf("Rust-only fixed-point bindings selection = %v, err %v; want %v", gotRust, err, wantRust)
	}
}

func TestFuzzV1CorpusAndGoVectorsSelectTheCSharpEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "csharp/board-vm-protocol", Language: "csharp"},
	}
	for _, change := range []string{
		"code/specs/fixtures/fuzz-v1/cases.json",
		"code/specs/fixtures/fuzz-v1/cases.tfv",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go",
	} {
		got, err := repositoryInputConsumersForChange([]string{change}, packages, "csharp")
		if err != nil {
			t.Fatal(err)
		}
		if want := map[string]bool{"csharp/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: csharp filter: got %v, want %v", change, got, want)
		}
		// Dropping the C# package fails closed: the row is a real consumer.
		if _, err := repositoryInputConsumersForChange([]string{change}, packages[1:], "csharp"); err == nil {
			t.Fatalf("%s with the C# engine package missing must fail closed", change)
		}
	}
	// The shared source glob selects the protocol package for FuzzEngine.cs;
	// root tests and the neighboring fuzz-v10 corpus remain excluded.
	for _, tc := range []struct {
		path string
		want map[string]bool
	}{
		{"code/packages/csharp/test-bootstrap/Fuzz/FuzzEngine.cs", map[string]bool{"csharp/board-vm-protocol": true}},
		{"code/packages/csharp/test-bootstrap/tests/CodingAdventures.TestBootstrap.Tests/FuzzReferenceVectorsTests.cs", map[string]bool{}},
		{"code/specs/fixtures/fuzz-v10/cases.json", map[string]bool{}},
	} {
		got, err := repositoryInputConsumersForChange([]string{tc.path}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, tc.want) {
			t.Fatalf("%s selected %v, err %v; want %v", tc.path, got, err, tc.want)
		}
	}
}

func TestFuzzV1AndGoReferenceVectorsSelectTheRubyEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	for _, input := range []string{
		"code/specs/fixtures/fuzz-v1/cases.json",
		"code/specs/fixtures/fuzz-v1/cases.tfv",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "ruby")
		if err != nil || !got["ruby/test_bootstrap"] {
			t.Fatalf("%s must select the Ruby engine: %v %v", input, got, err)
		}
		// With the Ruby package missing the selection fails closed.
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[:1], "ruby"); err == nil {
			t.Fatalf("%s with the Ruby engine package missing must fail closed", input)
		}
	}
	// Neighbouring files and the Ruby package's own tests are not these rows.
	for _, other := range []string{
		"code/specs/fixtures/fuzz-v10/cases.json",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go.bak",
		"code/packages/ruby/test_bootstrap/test/test_fuzz_corpus.rb",
		"code/packages/ruby/test_bootstrap/test/test_fuzz_vectors.rb",
	} {
		if got, err := repositoryInputConsumersForChange([]string{other}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select the Ruby rows: %v %v", other, got, err)
		}
	}
}

func TestFuzzV1AndGoReferenceVectorsSelectThePerlEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	for _, input := range []string{
		"code/specs/fixtures/fuzz-v1/cases.json",
		"code/specs/fixtures/fuzz-v1/cases.tfv",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "perl")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"perl/test-bootstrap": true}) {
			t.Fatalf("%s must select exactly the Perl engine under the perl filter: %v %v", input, got, err)
		}
		// With the Perl package missing the selection fails closed.
		without := []discovery.Package{packages[0], packages[2], packages[3]}
		if _, err := repositoryInputConsumersForChange([]string{input}, without, "perl"); err == nil {
			t.Fatalf("%s with the Perl engine package missing must fail closed", input)
		}
	}
	// The pbt-v1 row still selects it, through its own row.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.json"}, packages, "perl"); err != nil || !got["perl/test-bootstrap"] {
		t.Fatalf("pbt-v1 must still select the Perl engine: %v %v", got, err)
	}
	// Neighbouring files and the Perl package's own tests are not these rows.
	for _, other := range []string{
		"code/specs/fixtures/fuzz-v10/cases.json",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go.bak",
		"code/packages/perl/test-bootstrap/t/11-fuzz-mutate.t",
		"code/packages/perl/test-bootstrap/t/12-fuzz-corpus.t",
	} {
		if got, err := repositoryInputConsumersForChange([]string{other}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select the Perl rows: %v %v", other, got, err)
		}
	}
}

func TestPbtV1CorpusSelectsTheSwiftEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "swift/ct-compare", Language: "swift"},
	}
	// Only the packages whose language is in scope are required: a swift-only
	// run needs the Swift engine and no other lane's package.
	for _, path := range []string{"code/specs/fixtures/pbt-v1/cases.json", "code/specs/fixtures/pbt-v1/cases.tfv"} {
		got, err := repositoryInputConsumersForChange([]string{path}, packages, "swift")
		if err != nil {
			t.Fatal(err)
		}
		if want := map[string]bool{"swift/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, want %v", path, got, want)
		}
	}
	// A look-alike corpus directory and the engine's own sources are not corpus changes.
	for _, path := range []string{
		"code/specs/fixtures/pbt-v10/cases.json",
		"code/packages/swift/test-bootstrap/Tests/TestBootstrapTests/CorpusConformanceTests.swift",
		"code/packages/swift/test-bootstrap/Sources/TestBootstrap/Corpus.swift",
	} {
		if got, err := repositoryInputConsumersForChange([]string{path}, packages, "swift"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select the corpus row: %v %v", path, got, err)
		}
	}
	// The Swift engine package missing from discovery fails closed.
	if _, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.json"}, packages[:1], "swift"); err == nil {
		t.Fatal("a pbt-v1 corpus change with the Swift engine package missing must fail closed")
	}
}

func TestFuzzV1CorpusAndGoVectorsSelectTheCEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	for _, change := range []string{
		"code/specs/fixtures/fuzz-v1/cases.json",
		"code/specs/fixtures/fuzz-v1/cases.tfv",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go",
	} {
		got, err := repositoryInputConsumersForChange([]string{change}, packages, "c")
		if err != nil {
			t.Fatal(err)
		}
		if want := map[string]bool{"c/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: c filter: got %v, want %v", change, got, want)
		}
		// Dropping the C package fails closed: each row is a real consumer.
		if _, err := repositoryInputConsumersForChange([]string{change}, packages[1:], "c"); err == nil {
			t.Fatalf("%s with the C engine package missing must fail closed", change)
		}
	}
	// The C package's own sources and tests are selected by the package, not by a corpus row; neighbouring
	// fixture directories are not this corpus.
	for _, other := range []string{
		"code/packages/c/test-bootstrap/src/fuzz_engine.c",
		"code/packages/c/test-bootstrap/tests/test_fuzz_corpus.c",
		"code/packages/c/test-bootstrap/tests/test_fuzz_vectors.c",
		"code/specs/fixtures/fuzz-v10/cases.json",
	} {
		if got, err := repositoryInputConsumersForChange([]string{other}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select a corpus row: %v %v", other, got, err)
		}
	}
}

func TestFuzzV1CorpusAndGoVectorsSelectTheSwiftEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "swift/ct-compare", Language: "swift"},
	}
	// Both the corpus (JSON and its generated TFV) and Go's oracle table are Swift inputs.
	for _, input := range []string{
		"code/specs/fixtures/fuzz-v1/cases.json",
		"code/specs/fixtures/fuzz-v1/cases.tfv",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "swift")
		if err != nil {
			t.Fatal(err)
		}
		if want := map[string]bool{"swift/test-bootstrap": true}; !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, want %v", input, got, want)
		}
		// The Swift engine package missing from discovery fails closed.
		if _, err := repositoryInputConsumersForChange([]string{input}, append(packages[:1:1], packages[2]), "swift"); err == nil {
			t.Fatalf("%s with the Swift engine package missing must fail closed", input)
		}
	}
	// The pbt-v1 corpus still selects it through its own row, and the corpora stay distinct.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.json"}, packages, "swift"); err != nil || !got["swift/test-bootstrap"] {
		t.Fatalf("pbt-v1 must still select the Swift engine: %v %v", got, err)
	}
	// Look-alikes and the engine's own files are not rows.
	for _, other := range []string{
		"code/specs/fixtures/fuzz-v10/cases.json",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go.bak",
		"code/packages/go/test-bootstrap/fuzz/testdata/gen_reference_vectors.py",
		"code/packages/swift/test-bootstrap/Tests/TestBootstrapTests/FuzzCorpusConformanceTests.swift",
		"code/packages/swift/test-bootstrap/Sources/TestBootstrap/Fuzz/FuzzCorpus.swift",
	} {
		if got, err := repositoryInputConsumersForChange([]string{other}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select a corpus row: %v %v", other, got, err)
		}
	}
}

func TestPbtV1CorpusSelectsTheLuaEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "lua")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"lua/test_bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("lua filter: got %v, want %v", got, want)
	}
	// The generated TFV beside the JSON is part of the corpus directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.tfv"}, packages, "lua"); err != nil || !got["lua/test_bootstrap"] {
		t.Fatalf("cases.tfv must select the Lua engine too: %v %v", got, err)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[:3], "lua"); err == nil {
		t.Fatal("a corpus change with the Lua engine package missing must fail closed")
	}
	// The package's own tests are not a corpus change.
	if got, err := repositoryInputConsumersForChange([]string{"code/packages/lua/test_bootstrap/tests/test_corpus_conformance.lua"}, packages, "all"); err != nil || len(got) != 0 {
		t.Fatalf("a Lua test edit must not select anything here: %v %v", got, err)
	}
	// fuzz-v1 has its own row (VER06p); the pbt-v1 row above does not stand in for it.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/fuzz-v1/cases.json"}, packages, "lua"); err != nil || !got["lua/test_bootstrap"] {
		t.Fatalf("fuzz-v1 must select the Lua engine through its own row: %v %v", got, err)
	}
}

func TestFuzzV1AndGoReferenceVectorsSelectTheLuaEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "lua/ct-compare", Language: "lua"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	for _, input := range []string{
		"code/specs/fixtures/fuzz-v1/cases.json",
		"code/specs/fixtures/fuzz-v1/cases.tfv",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "lua")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"lua/test_bootstrap": true}) {
			t.Fatalf("%s must select exactly the Lua engine under the lua filter: %v %v", input, got, err)
		}
		// With the Lua package missing the selection fails closed.
		if _, err := repositoryInputConsumersForChange([]string{input}, []discovery.Package{packages[0], packages[1], packages[3], packages[4]}, "lua"); err == nil {
			t.Fatalf("%s with the Lua engine package missing must fail closed", input)
		}
		// Every other lane keeps its own row: the Ruby filter still selects only Ruby.
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "ruby"); err != nil || !reflect.DeepEqual(got, map[string]bool{"ruby/test_bootstrap": true}) {
			t.Fatalf("%s must still select exactly the Ruby engine under the ruby filter: %v %v", input, got, err)
		}
	}
	// The pbt-v1 corpus keeps its own row and still selects the Lua engine.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.json"}, packages, "lua"); err != nil || !got["lua/test_bootstrap"] {
		t.Fatalf("pbt-v1 must still select the Lua engine: %v %v", got, err)
	}
	// Neighbouring files and the Lua package's own tests are not these rows.
	for _, other := range []string{
		"code/specs/fixtures/fuzz-v10/cases.json",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go.bak",
		"code/packages/lua/test_bootstrap/tests/test_fuzz_corpus.lua",
		"code/packages/lua/test_bootstrap/tests/test_fuzz_vectors.lua",
		"code/packages/lua/test_bootstrap/src/coding_adventures/test_bootstrap/fuzz/corpus.lua",
	} {
		if got, err := repositoryInputConsumersForChange([]string{other}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select the Lua rows: %v %v", other, got, err)
		}
	}
}

func TestPbtV1CorpusSelectsTheElixirEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	corpus := []string{"code/specs/fixtures/pbt-v1/cases.json"}
	got, err := repositoryInputConsumersForChange(corpus, packages, "elixir")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"elixir/test_bootstrap": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("elixir filter: got %v, want %v", got, want)
	}
	// The generated TFV beside the JSON is part of the corpus directory.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.tfv"}, packages, "elixir"); err != nil || !got["elixir/test_bootstrap"] {
		t.Fatalf("cases.tfv must select the Elixir engine too: %v %v", got, err)
	}
	if _, err := repositoryInputConsumersForChange(corpus, packages[:3], "elixir"); err == nil {
		t.Fatal("a corpus change with the Elixir engine package missing must fail closed")
	}
	// The package's own tests are not a corpus change.
	if got, err := repositoryInputConsumersForChange([]string{"code/packages/elixir/test_bootstrap/test/corpus_conformance_test.exs"}, packages, "all"); err != nil || len(got) != 0 {
		t.Fatalf("an Elixir test edit must not select anything here: %v %v", got, err)
	}
	// fuzz-v1 is an Elixir input too, through its own row (VER06n), not this one.
	if isPbtV1Corpus("code/specs/fixtures/fuzz-v1/cases.json") {
		t.Fatal("fuzz-v1 must not match the pbt-v1 row")
	}
}

func TestFuzzV1AndGoReferenceVectorsSelectTheElixirEngine(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "rust/ct-compare", Language: "rust"},
	}
	for _, input := range []string{
		"code/specs/fixtures/fuzz-v1/cases.json",
		"code/specs/fixtures/fuzz-v1/cases.tfv",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "elixir")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"elixir/test_bootstrap": true}) {
			t.Fatalf("%s must select exactly the Elixir engine under the elixir filter: %v %v", input, got, err)
		}
		// With the Elixir package missing the selection fails closed.
		if _, err := repositoryInputConsumersForChange([]string{input}, []discovery.Package{packages[0], packages[1], packages[3]}, "elixir"); err == nil {
			t.Fatalf("%s with the Elixir engine package missing must fail closed", input)
		}
	}
	// The pbt-v1 corpus keeps its own row and still selects the Elixir engine.
	if got, err := repositoryInputConsumersForChange([]string{"code/specs/fixtures/pbt-v1/cases.json"}, packages, "elixir"); err != nil || !got["elixir/test_bootstrap"] {
		t.Fatalf("pbt-v1 must still select the Elixir engine: %v %v", got, err)
	}
	// Neighbouring files and the Elixir package's own tests are not these rows.
	for _, other := range []string{
		"code/specs/fixtures/fuzz-v10/cases.json",
		"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go.bak",
		"code/packages/elixir/test_bootstrap/test/fuzz_corpus_test.exs",
		"code/packages/elixir/test_bootstrap/lib/coding_adventures/test_bootstrap/fuzz/corpus.ex",
	} {
		if got, err := repositoryInputConsumersForChange([]string{other}, packages, "all"); err != nil || len(got) != 0 {
			t.Fatalf("%s must not select the Elixir rows: %v %v", other, got, err)
		}
	}
}

func TestRiscVD05FixtureRoutesActualTypeScriptConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
		{Name: "typescript/unix-history-simulator", Language: "typescript"}, // same basename, reusable package
		{Name: "typescript/adjacent", Language: "typescript"},
		{Name: "go/adjacent", Language: "go"},
	}
	want := map[string]bool{
		"typescript/riscv-core-adapter":              true,
		"typescript/programs/unix-history-simulator": true,
	}
	inputs := []string{riscvD05InputPath, riscvD05TypeScriptAdapterPath}
	for _, input := range inputs {
		wantAll := map[string]bool{}
		for packageName := range want {
			wantAll[packageName] = true
		}
		if input == riscvD05InputPath {
			wantAll["go/riscv-simulator"] = true
			wantAll["rust/riscv-simulator"] = true
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, wantAll) {
			t.Errorf("%s selected %v, err %v; want %v", input, got, err, wantAll)
		}
		got, err = repositoryInputConsumersForChange([]string{input}, packages, "typescript")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("typescript-only %s selected %v, err %v; want %v", input, got, err, want)
		}
		wantGo := map[string]bool{}
		wantRust := map[string]bool{}
		if input == riscvD05InputPath {
			wantGo["go/riscv-simulator"] = true
			wantRust["rust/riscv-simulator"] = true
		}
		got, err = repositoryInputConsumersForChange([]string{input}, packages, "go")
		if err != nil || !reflect.DeepEqual(got, wantGo) {
			t.Errorf("go-only %s selected %v, err %v; want %v", input, got, err, wantGo)
		}
		got, err = repositoryInputConsumersForChange([]string{input}, packages, "rust")
		if err != nil || !reflect.DeepEqual(got, wantRust) {
			t.Errorf("rust-only %s selected %v, err %v; want %v", input, got, err, wantRust)
		}
		// The removed side of a rename is an exact changed path and continues to
		// select the verifier that read it.
		got, err = repositoryInputConsumersForChange([]string{input, "docs/renamed-input.json"}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, wantAll) {
			t.Errorf("rename-away of %s selected %v, err %v; want %v", input, got, err, wantAll)
		}
	}
	for _, unrelated := range []string{
		riscvD05InputPath + ".bak",
		"code/specs/fixtures/go-riscv-d05-v1/trace.json",
		"code/specs/fixtures/go-riscv-d05-v1",
		riscvD05TypeScriptAdapterPath + ".bak",
		"code/specs/fixtures/go-riscv-d05-v1/test-adapters/typescript/other.test.ts",
		"docs/renamed-input.json",
	} {
		got, err := repositoryInputConsumersForChange([]string{unrelated}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("unrelated path %q selected %v, err %v; want none", unrelated, got, err)
		}
	}
	for packageName, want := range map[string][]string{
		"typescript/riscv-core-adapter": {
			riscvD05InputPath, riscvD05TypeScriptAdapterPath,
			goRiscvTopologyInputPath, rv32iTopologyTypeScriptAdapterPath,
		},
		"typescript/programs/unix-history-simulator": {riscvD05InputPath, goRiscvTopologyInputPath, osArchitectureProfilesPath, riscvD05TypeScriptAdapterPath},
	} {
		if got := repositoryInputsForPackage(packageName); !reflect.DeepEqual(got, want) {
			t.Errorf("%s RV32I repository inputs = %v, want exactly %v", packageName, got, want)
		}
	}
}

func TestRiscVD05FixtureRouteUsesDiscoveredProgramIdentity(t *testing.T) {
	_, sourceFile, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("could not locate build-tool test source")
	}
	codeRoot := filepath.Clean(filepath.Join(filepath.Dir(sourceFile), "..", "..", ".."))
	packageRoots := []string{
		filepath.Join(codeRoot, "packages", "typescript"),
		filepath.Join(codeRoot, "programs", "typescript"),
	}
	var discovered []discovery.Package
	for _, root := range packageRoots {
		packages, err := discovery.DiscoverPackages(root)
		if err != nil {
			t.Fatalf("discover %s: %v", root, err)
		}
		discovered = append(discovered, packages...)
	}
	want := map[string]bool{
		"typescript/riscv-core-adapter":              true,
		"typescript/programs/unix-history-simulator": true,
	}
	repoRoot := filepath.Dir(codeRoot)
	changedRoots, _, err := selectPackageRoots([]string{riscvD05InputPath}, nil, discovered, repoRoot, runtime.GOOS, "typescript")
	if err != nil || len(changedRoots) != 0 {
		t.Fatalf("fixture-only path produced package roots %v, err %v; want no in-package source roots", changedRoots, err)
	}
	consumers, err := repositoryInputConsumersForChange([]string{riscvD05InputPath}, discovered, "typescript")
	if err != nil || !reflect.DeepEqual(consumers, want) {
		t.Fatalf("fixture-only changed path selected consumers %v, err %v; want discovered consumers %v", consumers, err, want)
	}
	graph, err := resolver.ResolveDependencies(discovered)
	if err != nil {
		t.Fatalf("resolve discovered TypeScript package/program dependencies: %v", err)
	}
	if !graph.HasEdge("typescript/riscv-core-adapter", "typescript/programs/unix-history-simulator") {
		t.Fatal("workbench dependency edge to reusable RV32I adapter is missing")
	}
	if !graph.HasEdge("typescript/unix-history-simulator", "typescript/programs/unix-history-simulator") {
		t.Fatal("same-basename workbench dependency did not resolve to reusable package")
	}
	affected := affectedForGraphWithTriggers(graph, nil, changedRoots, nil, false)
	affected = withRepositoryInputConsumers(graph, affected, consumers)
	for packageName := range consumers {
		if !affected[packageName] {
			t.Errorf("fixture-only changed path's plan omits direct consumer %s", packageName)
		}
	}
	if !affected["typescript/unix-history-simulator"] {
		t.Error("fixture-only changed path's planned workbench prerequisite omits reusable Unix library")
	}
	for _, packageName := range []string{"typescript/unix-history-simulator", "typescript/programs/unix-history-simulator"} {
		found := false
		for _, pkg := range discovered {
			if pkg.Name == packageName {
				found = true
				break
			}
		}
		if !found {
			t.Fatalf("expected actual discovered identity %q", packageName)
		}
	}
	if got := repositoryInputsForPackage("typescript/programs/unix-history-simulator"); !reflect.DeepEqual(got, []string{riscvD05InputPath, goRiscvTopologyInputPath, osArchitectureProfilesPath, riscvD05TypeScriptAdapterPath}) {
		t.Fatalf("discovered workbench cache inputs = %v", got)
	}

	changedRoots, _, err = selectPackageRoots([]string{goRiscvTopologyInputPath}, nil, discovered, repoRoot, runtime.GOOS, "typescript")
	if err != nil || len(changedRoots) != 0 {
		t.Fatalf("D07 fixture-only path produced package roots %v, err %v; want no in-package source roots", changedRoots, err)
	}
	d07Consumers, err := repositoryInputConsumersForChange([]string{goRiscvTopologyInputPath}, discovered, "typescript")
	wantD07 := map[string]bool{
		"typescript/riscv-core-adapter":              true,
		"typescript/programs/unix-history-simulator": true,
	}
	if err != nil || !reflect.DeepEqual(d07Consumers, wantD07) {
		t.Fatalf("D07 input selected TypeScript consumers %v, err %v; want %v", d07Consumers, err, wantD07)
	}
	wantAdapterInputs := []string{
		riscvD05InputPath, riscvD05TypeScriptAdapterPath,
		goRiscvTopologyInputPath, rv32iTopologyTypeScriptAdapterPath,
	}
	if got := repositoryInputsForPackage("typescript/riscv-core-adapter"); !reflect.DeepEqual(got, wantAdapterInputs) {
		t.Fatalf("discovered adapter cache inputs = %v; want %v", got, wantAdapterInputs)
	}

	profileConsumers, err := repositoryInputConsumersForChange([]string{osArchitectureProfilesPath}, discovered, "typescript")
	wantProfiles := map[string]bool{
		"typescript/os-architecture-simulator":       true,
		"typescript/programs/unix-history-simulator": true,
	}
	if err != nil || !reflect.DeepEqual(profileConsumers, wantProfiles) {
		t.Fatalf("HOS03 profile input selected TypeScript consumers %v, err %v; want discovered package and workbench %v", profileConsumers, err, wantProfiles)
	}
}

func TestRiscVD05RepositoryInputsHashEveryExactFile(t *testing.T) {
	root := t.TempDir()
	for _, packageName := range []string{"typescript/riscv-core-adapter", "typescript/programs/unix-history-simulator"} {
		inputs := repositoryInputsForPackage(packageName)
		packagePath := "code/packages/typescript/riscv-core-adapter"
		if packageName == "typescript/programs/unix-history-simulator" {
			packagePath = "code/programs/typescript/unix-history-simulator"
		}
		packageRoot := filepath.Join(root, filepath.FromSlash(packagePath))
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "index.ts"), []byte("export {}\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		for _, input := range inputs {
			path := filepath.Join(root, filepath.FromSlash(input))
			if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		pkg := discovery.Package{Name: packageName, Language: "typescript", Path: packageRoot}
		for _, input := range inputs {
			before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
			if err != nil {
				t.Fatalf("%s hash before editing %s: %v", packageName, input, err)
			}
			path := filepath.Join(root, filepath.FromSlash(input))
			if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
				t.Fatal(err)
			}
			after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
			if err != nil {
				t.Fatalf("%s hash after editing %s: %v", packageName, input, err)
			}
			if before == after {
				t.Errorf("editing declared input %s did not change %s hash", input, packageName)
			}
			if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		for _, unread := range []string{goRiscvD05FixtureTracePath, goRiscvD05FixtureAdapterPath} {
			path := filepath.Join(root, filepath.FromSlash(unread))
			if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(path, []byte("Go-only D05 verifier input\n"), 0o644); err != nil {
				t.Fatal(err)
			}
			before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
			if err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(path, []byte("changed Go-only input\n"), 0o644); err != nil {
				t.Fatal(err)
			}
			after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
			if err != nil {
				t.Fatal(err)
			}
			if before != after {
				t.Fatalf("unread Go input %s changed %s hash", unread, packageName)
			}
		}
	}
}

func TestRiscVD05InputSelectsGoRustAndBothTypeScriptConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/riscv-simulator", Language: "go"},
		{Name: "rust/riscv-simulator", Language: "rust"},
		{Name: "typescript/riscv-core-adapter", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
		{Name: "typescript/unix-history-simulator", Language: "typescript"}, // reusable prerequisite, not a direct D05 consumer
	}
	wantInput := map[string]bool{
		"go/riscv-simulator": true, "rust/riscv-simulator": true,
		"typescript/riscv-core-adapter":              true,
		"typescript/programs/unix-history-simulator": true,
	}
	got, err := repositoryInputConsumersForChange([]string{goRiscvD05FixtureInputPath}, packages, "all")
	if err != nil || !reflect.DeepEqual(got, wantInput) {
		t.Fatalf("shared D05 input selected %v, err %v; want Go, Rust, adapter, and app %v", got, err, wantInput)
	}
	wantTypeScript := map[string]bool{
		"typescript/riscv-core-adapter":              true,
		"typescript/programs/unix-history-simulator": true,
	}
	got, err = repositoryInputConsumersForChange([]string{riscvD05TypeScriptAdapterPath}, packages, "all")
	if err != nil || !reflect.DeepEqual(got, wantTypeScript) {
		t.Fatalf("external TypeScript verifier selected %v, err %v; want %v", got, err, wantTypeScript)
	}
	for _, goOnly := range []string{goRiscvD05FixtureTracePath, goRiscvD05FixtureAdapterPath} {
		got, err = repositoryInputConsumersForChange([]string{goOnly}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"go/riscv-simulator": true}) {
			t.Errorf("Go-only D05 input %s selected %v, err %v", goOnly, got, err)
		}
	}
}

func TestPythonVirtualIOFixtureRoutesExactInputsAndBuildOnlyMachineEdge(t *testing.T) {
	const packageName = "python/virtual-io-profiles"
	const machinePackage = "python/os-architecture-simulator"
	packages := []discovery.Package{
		{Name: packageName, Language: "python"},
		{Name: machinePackage, Language: "python"},
		{Name: "python/virtual-deadline-queue", Language: "python"},
		{Name: "go/os-architecture-simulator", Language: "go"},
		{Name: "typescript/os-architecture-simulator", Language: "typescript"},
		{Name: "typescript/programs/unix-history-simulator", Language: "typescript"},
		{Name: "typescript/adjacent", Language: "typescript"},
		{Name: "rust/adjacent", Language: "rust"},
	}
	inputs := []string{virtualIOFixturePath, virtualIOPythonReplayPath}
	if got := repositoryInputsForPackage(packageName); !reflect.DeepEqual(got, inputs) {
		t.Fatalf("Python virtual-I/O cache inputs = %v, want %v", got, inputs)
	}
	exported := repositoryInputsByPackage()[packageName]
	if exported == nil || !reflect.DeepEqual(exported.paths, inputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Python virtual-I/O Kiln inputs = %#v, want exact files %v", exported, inputs)
	}
	if got := repositoryInputsForPackage(machinePackage); !reflect.DeepEqual(got, []string{osArchitectureProfilesPath, osArchitecturePythonVerifyPath}) {
		t.Fatalf("Python OS-architecture cache inputs changed: %v", got)
	}
	if got := repositoryInputsForPackage("go/os-architecture-simulator"); !reflect.DeepEqual(got, []string{
		osArchitectureProfilesPath, osArchitectureGoConformancePath, virtualIOFixturePath, virtualIOGoReplayPath,
	}) {
		t.Fatalf("Go HOS03/HOS03f cache inputs changed: %v", got)
	}
	for _, tc := range []struct {
		path                    string
		all, pythonOnly, goOnly map[string]bool
	}{
		{virtualIOFixturePath, map[string]bool{"go/os-architecture-simulator": true, packageName: true}, map[string]bool{packageName: true}, map[string]bool{"go/os-architecture-simulator": true}},
		{virtualIOPythonReplayPath, map[string]bool{packageName: true}, map[string]bool{packageName: true}, map[string]bool{}},
	} {
		for language, want := range map[string]map[string]bool{"all": tc.all, "python": tc.pythonOnly, "go": tc.goOnly} {
			got, err := repositoryInputConsumersForChange([]string{tc.path}, packages, language)
			if err != nil || (len(want) == 0 && len(got) != 0) || (len(want) != 0 && !reflect.DeepEqual(got, want)) {
				t.Errorf("%s under %s selected %v, err %v; want %v", tc.path, language, got, err, want)
			}
		}
	}
	for _, unrelated := range []string{
		"code/specs/fixtures/virtual-io-v1/cases.schema.json",
		"code/specs/fixtures/virtual-io-v1/README.md",
		"code/specs/fixtures/virtual-io-v1/cases.json.bak",
		"code/specs/fixtures/virtual-io-v10/cases.json",
		"code/specs/fixtures/virtual-io-v1/test-adapters/python",
	} {
		got, err := repositoryInputConsumersForChange([]string{unrelated}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("unread/lookalike path %q selected %v, err %v; want none", unrelated, got, err)
		}
	}
	if got, err := repositoryInputConsumersForChange([]string{osArchitectureProfilesPath}, packages, "all"); err != nil || !reflect.DeepEqual(got, map[string]bool{
		"go/os-architecture-simulator": true, machinePackage: true,
		"typescript/os-architecture-simulator":       true,
		"typescript/programs/unix-history-simulator": true,
	}) {
		t.Errorf("HOS03 profiles selected %v, err %v; Python VIO must remain separate", got, err)
	}
	if got, err := repositoryInputConsumersForChange([]string{osArchitecturePythonVerifyPath}, packages, "all"); err != nil || !reflect.DeepEqual(got, map[string]bool{machinePackage: true}) {
		t.Errorf("Python HOS03 verifier selected %v, err %v; want only %s", got, err, machinePackage)
	}

	root, err := filepath.Abs(filepath.Join("..", "..", "..", ".."))
	if err != nil {
		t.Fatal(err)
	}
	physical, err := discovery.DiscoverPackages(filepath.Join(root, "code", "packages", "python"))
	if err != nil {
		t.Fatal(err)
	}
	byName := make(map[string]discovery.Package, len(physical))
	for _, pkg := range physical {
		byName[pkg.Name] = pkg
	}
	consumer, ok := byName[packageName]
	if !ok {
		t.Fatalf("physical package %s was not discovered", packageName)
	}
	machine, ok := byName[machinePackage]
	if !ok {
		t.Fatalf("build-only provider %s was not discovered", machinePackage)
	}
	for _, platform := range []string{"linux", "windows"} {
		front := discovery.GetBuildFileForPlatform(consumer.Path, platform)
		wantFront := map[string]string{"linux": "BUILD", "windows": "BUILD_windows"}[platform]
		if filepath.Base(front) != wantFront {
			t.Fatalf("%s selected %s, want %s", platform, filepath.Base(front), wantFront)
		}
		content, err := os.ReadFile(front)
		if err != nil {
			t.Fatalf("read %s front: %v", platform, err)
		}
		if !strings.Contains(string(content), machinePackage) || !strings.Contains(string(content), "test-adapters") {
			t.Errorf("%s BUILD must declare HOS03 as a build edge and run the external adapter", platform)
		}
		platformConsumer := consumer
		platformConsumer.BuildContent = string(content)
		graph, err := resolver.ResolveDependencies([]discovery.Package{machine, platformConsumer})
		if err != nil {
			t.Fatalf("resolve %s dependency: %v", platform, err)
		}
		predecessors, err := graph.Predecessors(packageName)
		if err != nil || !reflect.DeepEqual(predecessors, []string{machinePackage}) {
			t.Errorf("%s prerequisites = %v, err %v; want [%s]", platform, predecessors, err, machinePackage)
		}
	}

	hashRoot := t.TempDir()
	packageRoot := filepath.Join(hashRoot, "code", "packages", "python", "virtual-io-profiles")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "probe.py"), []byte("probe = True\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range inputs {
		path := filepath.Join(hashRoot, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: packageName, Language: "python", Path: packageRoot}
	for _, input := range inputs {
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, hashRoot, inputs)
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(hashRoot, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, hashRoot, inputs)
		if err != nil || before == after {
			t.Errorf("editing routed input %s did not change cache key (err %v)", input, err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	profilePath := filepath.Join(hashRoot, filepath.FromSlash(osArchitectureProfilesPath))
	if err := os.MkdirAll(filepath.Dir(profilePath), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(profilePath, []byte("HOS03 profiles\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	before, err := hasher.HashPackageWithRepositoryInputs(pkg, hashRoot, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(profilePath, []byte("changed HOS03 profiles\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err := hasher.HashPackageWithRepositoryInputs(pkg, hashRoot, inputs)
	if err != nil || before != after {
		t.Errorf("HOS03 profile changed Python VIO hash: before %s after %s err %v", before, after, err)
	}
}

func TestPythonOpenFileDescriptionFixtureRoutesExactInputs(t *testing.T) {
	const packageName = "python/open-file-description"
	inputs := []string{openFileDescriptionFixturePath, openFileDescriptionPythonReplayPath}
	if got := repositoryInputsForPackage(packageName); !reflect.DeepEqual(got, inputs) {
		t.Fatalf("Python OFD repository inputs = %v, want %v", got, inputs)
	}
	exported := repositoryInputsByPackage()[packageName]
	if exported == nil || !reflect.DeepEqual(exported.paths, inputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Python OFD Kiln inputs = %#v, want exact files %v", exported, inputs)
	}
	packages := []discovery.Package{
		{Name: packageName, Language: "python"},
		{Name: "python/virtual-io-profiles", Language: "python"},
		{Name: "go/os-architecture-simulator", Language: "go"},
	}
	for _, changed := range inputs {
		for language, want := range map[string]map[string]bool{
			"all":    {packageName: true},
			"python": {packageName: true},
			"go":     {},
		} {
			got, err := repositoryInputConsumersForChange([]string{changed}, packages, language)
			if err != nil || len(got) != len(want) || (len(want) != 0 && !reflect.DeepEqual(got, want)) {
				t.Errorf("%s under %s selected %v, err %v; want %v", changed, language, got, err, want)
			}
		}
	}
	for _, unrelated := range []string{
		"code/specs/fixtures/open-file-description-v1",
		"code/specs/fixtures/open-file-description-v1/README.md",
		"code/specs/fixtures/open-file-description-v1/schema.json",
		openFileDescriptionFixturePath + ".bak",
		openFileDescriptionPythonReplayPath + ".bak",
	} {
		if isPythonOpenFileDescriptionFixtureInput(unrelated) {
			t.Errorf("Python OFD selector accepted lookalike %q", unrelated)
		}
		if got, err := repositoryInputConsumersForChange([]string{unrelated}, packages, "all"); err != nil || len(got) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", unrelated, got, err)
		}
	}
	if got, err := repositoryInputConsumersForChange([]string{openFileDescriptionFixturePath, "docs/renamed-descriptors.json"}, packages, "all"); err != nil || !reflect.DeepEqual(got, map[string]bool{packageName: true}) {
		t.Errorf("fixture rename-away selected %v, err %v; want only %s", got, err, packageName)
	}
	if got, err := repositoryInputConsumersForChange([]string{"docs/renamed-descriptors.json"}, packages, "all"); err != nil || len(got) != 0 {
		t.Errorf("renamed path selected %v, err %v; want none", got, err)
	}
	if got := repositoryInputsForPackage("python/virtual-io-profiles"); !reflect.DeepEqual(got, []string{virtualIOFixturePath, virtualIOPythonReplayPath}) {
		t.Errorf("existing Python VIO inputs changed: %v", got)
	}
	if got := repositoryInputsForPackage("go/os-architecture-simulator"); !reflect.DeepEqual(got, []string{
		osArchitectureProfilesPath, osArchitectureGoConformancePath, virtualIOFixturePath, virtualIOGoReplayPath,
	}) {
		t.Errorf("existing Go OS architecture/VIO inputs changed: %v", got)
	}
	physical, err := discovery.DiscoverPackages(filepath.Join("..", "..", "..", "..", "code", "packages", "python"))
	if err != nil {
		t.Fatal(err)
	}
	var consumer *discovery.Package
	for i := range physical {
		if physical[i].Name == packageName {
			consumer = &physical[i]
			break
		}
	}
	if consumer == nil {
		t.Fatalf("physical package %s was not discovered", packageName)
	}
	for _, platform := range []string{"linux", "windows"} {
		front := discovery.GetBuildFileForPlatform(consumer.Path, platform)
		content, err := os.ReadFile(front)
		if err != nil {
			t.Fatalf("read %s build front: %v", platform, err)
		}
		if !strings.Contains(strings.ReplaceAll(string(content), "\\", "/"), "test-adapters/python/replay.py") {
			t.Errorf("%s BUILD does not run the external HOS04b adapter", platform)
		}
	}
	root, err := filepath.Abs(filepath.Join("..", "..", "..", ".."))
	if err != nil {
		t.Fatal(err)
	}
	fixture, err := os.ReadFile(filepath.Join(root, filepath.FromSlash(openFileDescriptionFixturePath)))
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(fixture)
	if got, want := hex.EncodeToString(sum[:]), "1e8492d9d3ed374d4d29b70b03f30ee40bc02d618f0381e098fd336d015126cb"; got != want {
		t.Errorf("HOS04b descriptor fixture SHA-256 = %s, want %s", got, want)
	}
}

// TestWarrantLayoutFixtureSelectsBothFrontEnds checks that VER04z's shared
// source/layout fixtures re-run both readers: Rust, which regenerates
// expected.json and checks it, and Go, which compares its own answers. The
// Rust check lives in its own program so that warrant-grammar's many
// dependents are not re-tested for a fixture change.
func TestWarrantLayoutFixtureSelectsBothFrontEnds(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/programs/warrant-layout-dump", Language: "rust"},
		{Name: "go/warrant-syntax", Language: "go"},
		{Name: "go/warrant-corpus", Language: "go"},
	}
	for _, changed := range []string{
		"code/specs/fixtures/warrant-layout-v1/expected.json",
		"code/specs/fixtures/warrant-layout-v1/inputs/edge-bom.wsrc",
	} {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		want := map[string]bool{"rust/programs/warrant-layout-dump": true, "go/warrant-syntax": true}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s selected %v, err %v; want %v", changed, got, err, want)
		}
		if got, err := repositoryInputConsumersForChange([]string{changed}, packages, "go"); err != nil || !reflect.DeepEqual(got, map[string]bool{"go/warrant-syntax": true}) {
			t.Fatalf("go-only selection got %v, err %v", got, err)
		}
	}
	for changed, shouldMatch := range map[string]bool{
		"code/specs/fixtures/warrant-layout-v1/expected.json":  true,
		"code/specs/fixtures/warrant-layout-v10/expected.json": false,
		"code/specs/fixtures/warrant-layout-v1-old/x":          false,
		"code/specs/fixtures/warrant-layout-v1":                false,
	} {
		if got := isWarrantLayoutFixture(changed); got != shouldMatch {
			t.Errorf("isWarrantLayoutFixture(%q) = %v, want %v", changed, got, shouldMatch)
		}
	}
}

// TestMosaicPilotContractInputsSelectTheContractGate: a change to a pilot
// contract or to a piloted component re-runs the gate.
func TestMosaicPilotContractInputsSelectTheContractGate(t *testing.T) {
	root := toolchainFixtureRepoRoot(t)
	packages, err := discovery.DiscoverPackages(filepath.Join(root, "code"))
	if err != nil {
		t.Fatal(err)
	}
	const src = "code/packages/mosaic/mosaic-pkg-toolkit/src/"
	inputs := []string{
		"code/packages/mosaic/mosaic-pkg-toolkit/mosaic-package.toml",
		"code/specs/contracts/mosaic-pilot-button/mosaic-pilot-button.warrant",
		"code/specs/contracts/mosaic-pilot-new/anything",
		src + "Button.mil",
		src + "SegmentedControl.dark.msl",
		src + "Accordion.high-contrast.msl",
		src + "Accordion.hostile.json",
	}
	for _, path := range inputs {
		got, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil || !got["rust/mosaic-warrant-gate"] {
			t.Errorf("%s: gate not selected, err %v", path, err)
		}
	}
	for _, path := range []string{
		src + "ButtonGroup.mil",
		src + "Card.mil",
		"code/specs/contracts/mosaic-component-pilots/README.md",
	} {
		if isMosaicPilotContractInput(path) {
			t.Errorf("%s must not be an input", path)
		}
	}
}

// TestCIReconcilesComponentContractsOnFullMainBuilds pins the UI95 7.2 step:
// the gate's BUILD only samples the typo walk, so losing this step would leave
// the exhaustive walk and the whole-repository pass never running.
func TestCIReconcilesComponentContractsOnFullMainBuilds(t *testing.T) {
	content, err := os.ReadFile(filepath.Join(toolchainFixtureRepoRoot(t), ".github", "workflows", "ci.yml"))
	if err != nil {
		t.Fatal(err)
	}
	workflow := strings.ReplaceAll(string(content), "\r\n", "\n")
	_, step, found := strings.Cut(workflow, "      - name: Reconcile component contracts\n")
	if !found {
		t.Fatal("ci.yml has no step `Reconcile component contracts`")
	}
	step, _, _ = strings.Cut(step, "\n      - name: ")
	cargo := "--locked --manifest-path code/packages/rust/Cargo.toml -p mosaic-warrant-gate -- --reconcile ."
	for _, want := range []string{
		"        if: ${{ !cancelled() && needs.detect.outputs.full_build == 'true' && github.ref == 'refs/heads/main' && matrix.os == 'ubuntu-latest' && matrix.shard_index == 0 }}\n",
		"        timeout-minutes: 20\n",
		"cargo run " + cargo + "\n",
		"cargo test --locked --release --manifest-path code/packages/rust/Cargo.toml -p mosaic-warrant-gate -- --ignored",
	} {
		if !strings.Contains(step+"\n", want) {
			t.Errorf("the step lacks %q", want)
		}
	}
	if strings.Contains(step, "continue-on-error") {
		t.Error("a failure of the step must fail the job")
	}
}

func TestNeutralFontFixtureRoutesExactRustConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/font-subset", Language: "rust"},
		{Name: "rust/glyph-parser", Language: "rust"},
		{Name: "rust/pdf", Language: "rust"},
		{Name: "rust/font-parser", Language: "rust"},
		{Name: "typescript/human-language-data", Language: "typescript"},
	}
	want := map[string]bool{"rust/font-subset": true, "rust/glyph-parser": true, "rust/pdf": true}
	inputs := []string{
		"code/fixtures/fonts/Inter-Regular.ttf",
		"code/fixtures/fonts/NotoSansJP-Subset.ttf",
		"code/fixtures/fonts/NotoSansTamil-Static.ttf",
	}
	for _, input := range inputs {
		for _, language := range []string{"all", "rust"} {
			got, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("%s/%s selected %v, err %v; want %v", language, input, got, err, want)
			}
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "typescript")
		if err != nil || len(got) != 0 {
			t.Fatalf("TypeScript filter selected %v, err %v", got, err)
		}
	}
	for _, path := range []string{
		"code/fixtures/fonts/OFL.txt",
		"code/fixtures/fonts/NotoSansTamil-Static.ttf.bak",
		"code/learning/human-languages/_fonts/NotoSansTamil-Static.ttf",
	} {
		got, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Fatalf("unrelated font path %s selected %v, err %v", path, got, err)
		}
	}
	for consumer := range want {
		if got := repositoryInputsForPackage(consumer); !reflect.DeepEqual(got, inputs) {
			t.Fatalf("cache inputs for %s = %v, want %v", consumer, got, inputs)
		}
	}
}
