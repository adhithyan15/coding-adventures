package main

import (
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/globmatch"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/validator"
)

func TestWarrantGrammarInputsSelectTheirConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/vos-pool-any", Language: "rust"},
		{Name: "rust/vos-pool-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-any", Language: "rust"},
		{Name: "rust/vos-sched-fp-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-rr", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "rust/test-bootstrap", Language: "rust"},
		{Name: "dart/test-bootstrap", Language: "dart"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "haskell/test-bootstrap", Language: "haskell"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "ocaml/test-bootstrap", Language: "ocaml"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "unknown/products", Language: "unknown"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
	}
	for _, input := range []string{
		"code/grammars/warrant/warrant.tokens",
		"code/grammars/warrant/warrant.grammar",
		"code/specs/fixtures/warrant-syntax-v1/cases.json",
		"code/specs/fixtures/warrant-syntax-v1/cases.tfv",
		"code/specs/fixtures/warrant-syntax-v2/cases.json",
		"code/specs/fixtures/warrant-profile-algorithm-v1/bind-pos-realizes.bindings",
		"code/specs/fixtures/warrant-vectors-synthetic-v1/digests.tfv",
		"code/specs/fixtures/warrant-vectors-synthetic-v1/generate.py",
		"code/scripts/warrant_syntax_corpus.py",
		"code/scripts/tests/test_warrant_syntax_corpus.py",
		// WD-HARN1c: the shared negative-control checker and its tests.
		"code/scripts/warrant_negctl.py",
		"code/scripts/tests/test_warrant_negctl.py",
		"code/specs/VER04-warrant-language.md",
		"code/specs/VER04a-warrant-source-admission.md",
	} {
		if !isWarrantGrammarInput(input) {
			t.Fatalf("missing Warrant input: %s", input)
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		want := map[string]bool{"rust/warrant-grammar": true}
		if input == "code/grammars/warrant/warrant.tokens" || input == "code/grammars/warrant/warrant.grammar" || input == "code/scripts/warrant_negctl.py" || input == "code/scripts/tests/test_warrant_negctl.py" {
			want["rust/board-vm-ir"] = true
		}
		if input == "code/scripts/warrant_negctl.py" || input == "code/scripts/tests/test_warrant_negctl.py" {
			want["rust/board-vm-protocol"] = true
		}
		if input == "code/specs/VER04-warrant-language.md" {
			// This spec is also an explicit products renderer input; keep the
			// expected consumer independent of the production path predicate.
			want["unknown/products"] = true
		}
		if input == "code/scripts/warrant_negctl.py" {
			// Warrant consumers, the TS mutant controller, and VOS implementations with
			// BUILD sabotage suites share this process supervisor.
			// The CRC Warrant oracle also imports the shared process supervisor.
			want["rust/board-vm-client"] = true
			want["rust/board-vm-bluetooth"] = true
			want["python/warrant-oracle"] = true
			want["typescript/board-vm-client"] = true
			want["rust/vos-pool-any"] = true
			want["rust/vos-pool-bitmap"] = true
			want["rust/vos-sched-any"] = true
			want["rust/vos-sched-fp-bitmap"] = true
			want["rust/vos-sched-rr"] = true
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, err %v; want %v", input, got, err, want)
		}
		for missing := range want {
			withoutConsumer := make([]discovery.Package, 0, len(packages)-1)
			for _, pkg := range packages {
				if pkg.Name != missing {
					withoutConsumer = append(withoutConsumer, pkg)
				}
			}
			_, err := repositoryInputConsumersForChange([]string{input}, withoutConsumer, "all")
			if err == nil || !strings.Contains(err.Error(), `repository input consumer "`+missing+`"`) {
				t.Fatalf("%s: missing %s diagnostic = %v", input, missing, err)
			}
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "go"); err != nil || len(got) != 0 {
			t.Fatalf("language filtering: %v, %v", got, err)
		}
	}
	for _, input := range []string{
		"code/grammars/warrantish/warrant.tokens", "code/grammars/warrant",
		"code/specs/fixtures/warrant-syntax-v10/cases.json",
		"code/specs/fixtures/warrant-syntax-v20/cases.json",
		"code/specs/fixtures/warrant-profile-algorithm-v10/x.bindings",
		"code/specs/fixtures/warrant-profile-algorithm-v1",
		"code/specs/fixtures/warrant-syntax-v1", "docs/code/grammars/warrant/warrant.tokens",
		"code/specs/fixtures/warrant-vectors-synthetic-v10/digests.tfv",
		"code/specs/fixtures/warrant-vectors-synthetic-v1",
		`code\grammars\warrant\warrant.tokens`, "code/scripts/warrant_syntax_corpus.pyc",
		"code/scripts/tests/test_warrant_syntax_corpus.pyc", "code/specs/VER04-warrant-language.md.bak",
		"code/scripts/warrant_negctl.pyc", "code/scripts/tests/test_warrant_negctl.pyc",
		"code/scripts/warrant_negctl_extra.py", "code/scripts/tests/test_warrant_negctl.py.bak",
		"code/scripts/sub/warrant_negctl.py",
	} {
		if isWarrantGrammarInput(input) {
			t.Errorf("Warrant lookalike selected: %s", input)
		}
	}
	got, err := repositoryInputConsumersForChange([]string{"code/scripts/tfv.py"}, packages, "all")
	want := map[string]bool{"rust/warrant-grammar": true, "rust/ct-compare": true, "rust/test-bootstrap": true, "dart/test-bootstrap": true, "java/test-bootstrap": true, "swift/test-bootstrap": true, "elixir/test_bootstrap": true, "haskell/test-bootstrap": true, "perl/test-bootstrap": true, "ruby/test_bootstrap": true, "go/test-bootstrap": true, "python/test-bootstrap": true, "lua/test_bootstrap": true, "kotlin/test-bootstrap": true, "csharp/test-bootstrap": true, "c/test-bootstrap": true, "cpp/test-bootstrap": true, "fsharp/test-bootstrap": true, "ocaml/test-bootstrap": true, "rust/ca-assurance-report": true}
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("shared TFV must select every consumer: %v, %v", got, err)
	}
}

func TestBoardVMTableInputsSelectAndHashTheCompatibilitySweep(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
	}
	crcConsumers := map[string]bool{"rust/warrant-grammar": true, "rust/board-vm-protocol": true}
	irConsumers := map[string]bool{"rust/warrant-grammar": true, "rust/board-vm-ir": true}
	for _, input := range warrantGrammarBoardVMTablePaths {
		if !isWarrantGrammarInput(input) {
			t.Errorf("exact table input is missing from Warrant grammar matcher: %s", input)
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		wantConsumers := crcConsumers
		if strings.Contains(input, "board-vm-ir") {
			wantConsumers = irConsumers
		}
		if err != nil || !reflect.DeepEqual(got, wantConsumers) {
			t.Errorf("%s selected %v, err %v; want direct grammar and adopter consumers %v", input, got, err, wantConsumers)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "rust"); err != nil || !reflect.DeepEqual(got, wantConsumers) {
			t.Errorf("Rust filter for %s selected %v, err %v", input, got, err)
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, []discovery.Package{packages[1], packages[2]}, "all"); err == nil {
			t.Errorf("missing warrant-grammar consumer did not fail closed for %s", input)
		}
	}
	for _, lookalike := range []string{
		"code/specs/fixtures/board-vm-crc16-v1/crc16-singletons.tfv.bak",
		"code/specs/fixtures/board-vm-crc16-v10/crc16-singletons.tfv",
		"code/specs/fixtures/board-vm-crc16-v1/nested/crc16_singletons.tfv",
		"code/packages/rust/board-vm-protocol/tests/generated/tables/crc16_singletons.tfv.bak",
		"code/packages/rust/board-vm-protocol/tests/generated/tables-extra/crc16_singletons.tfv",
	} {
		if isWarrantGrammarInput(lookalike) {
			t.Errorf("Warrant grammar matcher accepted table lookalike %q", lookalike)
		}
		got, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || got["rust/warrant-grammar"] {
			t.Errorf("lookalike %q unexpectedly selected warrant-grammar: %v, %v", lookalike, got, err)
		}
	}

	consumer := repositoryInputsByPackage()["rust/warrant-grammar"]
	if consumer == nil || consumer.unknown || len(consumer.globs) == 0 {
		t.Fatalf("Warrant grammar direct inputs were not exported: %#v", consumer)
	}
	for _, input := range warrantGrammarBoardVMTablePaths {
		found := false
		for _, path := range consumer.paths {
			if path == input {
				found = true
				break
			}
		}
		if !found {
			t.Errorf("exact table input %s missing from Kiln package input export", input)
		}
	}

	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "warrant-grammar")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker.rs"), []byte("// package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := repositoryInputsForPackage("rust/warrant-grammar")
	if !reflect.DeepEqual(inputs, warrantGrammarBoardVMCompatPaths) {
		t.Fatalf("fallback provider hash inputs = %v; want %v", inputs, warrantGrammarBoardVMCompatPaths)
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
	pkg := discovery.Package{Name: "rust/warrant-grammar", Language: "rust", Path: packageRoot}
	for _, input := range inputs {
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before == after {
			t.Errorf("editing exact table input %s did not change provider hash", input)
		}
	}
}

func TestFixtureInputsChangeProductionWarrantGrammarHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "warrant-grammar")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker.rs"), []byte("// package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range warrantGrammarPaths {
		path := filepath.Join(root, filepath.FromSlash(input))
		if containsString(warrantGrammarTreePaths, input) {
			if err := os.MkdirAll(path, 0o755); err != nil {
				t.Fatal(err)
			}
			marker := filepath.Join(path, "marker")
			if err := os.WriteFile(marker, []byte("tree\n"), 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/warrant-grammar", Language: "rust", Path: packageRoot}
	for _, input := range []string{
		"code/specs/fixtures/warrant-syntax-v2/cases.json",
		"code/specs/fixtures/board-vm-crc16-v1/crc16-singletons.tfv",
		"code/packages/rust/board-vm-protocol/tests/generated/tables/crc16_singletons.tfv",
		"code/specs/fixtures/board-vm-ir-v1/call-u8.tfv",
		"code/specs/fixtures/board-vm-ir-v1/call-u16.tfv",
		"code/packages/rust/board-vm-ir/tests/generated/tables/call_u8.tfv",
		"code/packages/rust/board-vm-ir/tests/generated/tables/call_u16.tfv",
	} {
		before, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatalf("production dispatch before editing %s: %v", input, err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("changed fixture bytes\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatalf("production dispatch after editing %s: %v", input, err)
		}
		if before == after {
			t.Errorf("editing fixture input %s did not change the production Warrant grammar hash", input)
		}
	}
}

func TestWarrantLaneArtifactsSelectGrammarAndAssuranceConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "rust/test-bootstrap", Language: "rust"},
		{Name: "dart/test-bootstrap", Language: "dart"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "swift/test-bootstrap", Language: "swift"},
		{Name: "elixir/test_bootstrap", Language: "elixir"},
		{Name: "haskell/test-bootstrap", Language: "haskell"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "go/test-bootstrap", Language: "go"},
		{Name: "python/test-bootstrap", Language: "python"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "ocaml/test-bootstrap", Language: "ocaml"},
		{Name: "python/warrant-corpus", Language: "python"},
		{Name: "python/ct-compare", Language: "python"},
		{Name: "typescript/warrant-corpus", Language: "typescript"},
		{Name: "typescript/ct-compare", Language: "typescript"},
		{Name: "go/warrant-corpus", Language: "go"},
		{Name: "go/ct-compare", Language: "go"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "rust/warrant-corpus-gen", Language: "rust"},
		{Name: "rust/arithmetic", Language: "rust"},
		{Name: "rust/gf256", Language: "rust"},
		{Name: "rust/logic-gates", Language: "rust"},
		{Name: "rust/lzw", Language: "rust"},
		{Name: "rust/wasm-leb128", Language: "rust"},
	}
	for _, input := range []string{
		"code/specs/ct-compare.warrant",
		"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.schema.json",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		want := map[string]bool{"rust/warrant-grammar": true, "rust/ca-assurance-report": true}
		if isWarrantPythonLaneCorpusInput(input) {
			// WD-101: the Python lane runner and the ct-compare pilot also
			// read the spec, the corpus and the registry.
			want["python/warrant-corpus"] = true
			want["python/ct-compare"] = true
		}
		if isWarrantTypeScriptLaneCorpusInput(input) {
			// WD-102: the TypeScript lane runner and its ct-compare pilot
			// read the same spec, corpus and registry.
			want["typescript/warrant-corpus"] = true
			want["typescript/ct-compare"] = true
		}
		if isWarrantGoLaneCorpusInput(input) {
			// WD-103: the Go lane runner and its ct-compare pilot read the same
			// spec, corpus and registry.
			want["go/warrant-corpus"] = true
			want["go/ct-compare"] = true
		}
		if isWarrantLaneRegistryInput(input) {
			// WD-004b2: every assurance_report.json lists a rung per registry lane.
			for _, name := range []string{"arithmetic", "ct-compare", "gf256", "logic-gates", "lzw", "wasm-leb128"} {
				want["rust/"+name] = true
			}
		}
		if isWarrantOracleInput(input) {
			// VER04r S4: the independent oracle parses the spec and gates the corpus.
			want["python/warrant-oracle"] = true
		}
		if isWarrantCorpusGenInput(input) || isWarrantCorpusGenEmbeddedInput(input) {
			// CV2-S3d: the generator's BUILD runs --check against the committed v2 fixture.
			want["rust/warrant-corpus-gen"] = true
		}
		if input == "code/specs/ct-compare.warrant" {
			// CV2-F13: its BUILD checks the committed evidence against this spec.
			want["rust/ct-compare"] = true
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, err %v", input, got, err)
		}
	}
	got, err := repositoryInputConsumersForChange([]string{"code/scripts/tfv.py"}, packages, "all")
	want := map[string]bool{"rust/warrant-grammar": true, "rust/ca-assurance-report": true, "rust/ct-compare": true, "rust/test-bootstrap": true, "dart/test-bootstrap": true, "java/test-bootstrap": true, "swift/test-bootstrap": true, "elixir/test_bootstrap": true, "haskell/test-bootstrap": true, "perl/test-bootstrap": true, "ruby/test_bootstrap": true, "go/test-bootstrap": true, "python/test-bootstrap": true, "lua/test_bootstrap": true, "kotlin/test-bootstrap": true, "csharp/test-bootstrap": true, "c/test-bootstrap": true, "cpp/test-bootstrap": true, "fsharp/test-bootstrap": true, "ocaml/test-bootstrap": true}
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("shared TFV: got %v, err %v", got, err)
	}
	for _, input := range []string{
		"code/specs/fixtures/ct-compare-warrant-v10/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.backup.json",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("lookalike %s: got %v, err %v", input, got, err)
		}
	}
	// A lookalike *path* to the ct-compare document is still a .warrant file,
	// so it selects the grammar guard (and only that): the guard checks every
	// document wherever it lives.
	got, err = repositoryInputConsumersForChange([]string{"docs/code/specs/ct-compare.warrant"}, packages, "all")
	if err != nil || !reflect.DeepEqual(got, map[string]bool{"rust/warrant-grammar": true}) {
		t.Errorf("nested ct-compare.warrant: got %v, err %v", got, err)
	}
}

// WD-101: the Python Warrant lane. The runner package is installed into the
// pilot as a sibling editable dev dependency, which is not a build-graph edge,
// so only a registered repository input makes a runner edit rebuild the pilot.
func TestPythonWarrantLaneInputsSelectTheirConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/warrant-corpus", Language: "python"},
		{Name: "python/ct-compare", Language: "python"},
		{Name: "python/warrant-oracle", Language: "python"},
	}
	corpusFiles := []string{
		"code/specs/ct-compare.warrant",
		"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
	}
	for _, input := range corpusFiles {
		// The language filter isolates the Python consumers from the Rust
		// ones that read the same spec and corpus.
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "python")
		want := map[string]bool{"python/warrant-corpus": true, "python/ct-compare": true}
		if isWarrantOracleInput(input) {
			want["python/warrant-oracle"] = true
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, err %v", input, got, err)
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[:1], "python"); err == nil {
			t.Fatalf("%s: a missing Python lane consumer must fail closed", input)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "ruby"); err != nil || len(got) != 0 {
			t.Fatalf("%s: language filtering: %v, %v", input, got, err)
		}
	}

	// An edit to the runner selects the pilot (the runner selects itself
	// through the normal package mapping, not through this table).
	got, err := repositoryInputConsumersForChange([]string{"code/packages/python/warrant-corpus/src/coding_adventures_warrant_corpus/runner.py"}, packages, "python")
	want := map[string]bool{"python/ct-compare": true}
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("runner edit: got %v, err %v", got, err)
	}

	for _, input := range []string{
		"code/specs/fixtures/ct-compare-warrant-v10/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.schema.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.backup.json",
		"code/packages/python/warrant-corpus-extra/src/x.py",
		"code/packages/python/warrant-corpus",
		"docs/code/specs/ct-compare.warrant",
		`code\packages\python\warrant-corpus\src\x.py`,
	} {
		if isWarrantPythonLanePilotInput(input) {
			t.Errorf("lookalike selected the pilot: %s", input)
		}
	}
}

// WD-102: the TypeScript Warrant lane. The pilot names the runner as a file:
// devDependency, but its committed manifest embeds the runner's source digest,
// so a runner edit selects the pilot by an explicit registered prefix too.
func TestTypeScriptWarrantLaneInputsSelectTheirConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "typescript/warrant-corpus", Language: "typescript"},
		{Name: "typescript/ct-compare", Language: "typescript"},
	}
	corpusFiles := []string{
		"code/specs/ct-compare.warrant",
		"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
	}
	for _, input := range corpusFiles {
		// The language filter isolates the TypeScript consumers from the Rust
		// and Python ones that read the same spec and corpus.
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "typescript")
		want := map[string]bool{"typescript/warrant-corpus": true, "typescript/ct-compare": true}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, err %v", input, got, err)
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[:1], "typescript"); err == nil {
			t.Fatalf("%s: a missing TypeScript lane consumer must fail closed", input)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "ruby"); err != nil || len(got) != 0 {
			t.Fatalf("%s: language filtering: %v, %v", input, got, err)
		}
	}

	// An edit to the runner selects the pilot (the runner selects itself
	// through the normal package mapping, not through this table).
	got, err := repositoryInputConsumersForChange([]string{"code/packages/typescript/warrant-corpus/src/runner.ts"}, packages, "typescript")
	want := map[string]bool{"typescript/ct-compare": true}
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("runner edit: got %v, err %v", got, err)
	}

	for _, input := range []string{
		"code/specs/fixtures/ct-compare-warrant-v10/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.schema.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.backup.json",
		"code/packages/typescript/warrant-corpus-extra/src/x.ts",
		"code/packages/typescript/warrant-corpus",
		"code/packages/python/warrant-corpus/src/coding_adventures_warrant_corpus/runner.py",
		"docs/code/specs/ct-compare.warrant",
		`code\packages\typescript\warrant-corpus\src\x.ts`,
	} {
		if isWarrantTypeScriptLanePilotInput(input) {
			t.Errorf("lookalike selected the pilot: %s", input)
		}
	}
}

// WD-103: the Go Warrant lane. The pilot's go.mod requires the runner (a graph
// edge), but its committed manifest embeds the runner's source digest, so a
// runner edit selects the pilot by an explicit registered prefix too.
func TestGoWarrantLaneInputsSelectTheirConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/warrant-corpus", Language: "go"},
		{Name: "go/ct-compare", Language: "go"},
	}
	corpusFiles := []string{
		"code/specs/ct-compare.warrant",
		"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
	}
	for _, input := range corpusFiles {
		// The language filter isolates the Go consumers from the Rust, Python
		// and TypeScript ones that read the same spec and corpus.
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "go")
		want := map[string]bool{"go/warrant-corpus": true, "go/ct-compare": true}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, err %v", input, got, err)
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[:1], "go"); err == nil {
			t.Fatalf("%s: a missing Go lane consumer must fail closed", input)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "ruby"); err != nil || len(got) != 0 {
			t.Fatalf("%s: language filtering: %v, %v", input, got, err)
		}
	}

	// An edit to the runner selects the pilot (the runner selects itself through
	// the normal package mapping, not through this table).
	got, err := repositoryInputConsumersForChange([]string{"code/packages/go/warrant-corpus/runner.go"}, packages, "go")
	want := map[string]bool{"go/ct-compare": true}
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("runner edit: got %v, err %v", got, err)
	}

	for _, input := range []string{
		"code/specs/fixtures/ct-compare-warrant-v10/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.schema.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.backup.json",
		"code/packages/go/warrant-corpus-extra/x.go",
		"code/packages/go/warrant-corpus",
		"code/packages/typescript/warrant-corpus/src/runner.ts",
		"docs/code/specs/ct-compare.warrant",
		`code\packages\go\warrant-corpus\x.go`,
	} {
		if isWarrantGoLanePilotInput(input) {
			t.Errorf("lookalike selected the pilot: %s", input)
		}
	}
}

// WD-100: the shared runner conformance fixture is read by the own tests of
// every lane runner (Python, TypeScript and Go, R23), so an edit selects each
// runner package and nothing else; a lookalike directory selects nothing, and a
// missing runner fails closed.
func TestWarrantConformanceFixtureSelectsEveryRunnerPackage(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/warrant-corpus", Language: "python"},
		{Name: "python/ct-compare", Language: "python"},
		{Name: "typescript/warrant-corpus", Language: "typescript"},
		{Name: "typescript/ct-compare", Language: "typescript"},
		{Name: "go/warrant-corpus", Language: "go"},
		{Name: "go/ct-compare", Language: "go"},
		{Name: "python/warrant-oracle", Language: "python"},
	}
	for _, input := range []string{
		"code/specs/fixtures/warrant-corpus-conformance-v1/json.json",
		"code/specs/fixtures/warrant-corpus-conformance-v1/index.json",
		"code/specs/fixtures/warrant-corpus-conformance-v1/.gitattributes",
		"code/specs/fixtures/warrant-corpus-conformance-v1/v2-chunk.json",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		// S5b: the oracle's BUILD runs make_conformance.py --check against the fixture, so it is selected too.
		want := map[string]bool{"python/warrant-corpus": true, "typescript/warrant-corpus": true, "go/warrant-corpus": true, "python/warrant-oracle": true}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, err %v", input, got, err)
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[1:2], "python"); err == nil {
			t.Fatalf("%s: a missing runner package must fail closed", input)
		}
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[5:6], "go"); err == nil {
			t.Fatalf("%s: a missing Go runner package must fail closed", input)
		}
	}
	for _, input := range []string{
		"code/specs/fixtures/warrant-corpus-conformance-v10/json.json",
		"code/specs/fixtures/warrant-corpus-conformance-v1",
		"docs/code/specs/fixtures/warrant-corpus-conformance-v1/json.json",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("lookalike %s: got %v, err %v", input, got, err)
		}
	}
}

// VER04r S5b (R23): the oracle's BUILD runs make_conformance.py --check against the conformance fixture
// directory, the v1 checker script and that script's tests, so an edit to any of them selects the oracle;
// the script and its test select nothing else (the lane runners read only the fixture). A lookalike path
// selects nothing.
func TestWarrantConformanceKitInputsSelectTheOracle(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/warrant-corpus", Language: "python"},
		{Name: "typescript/warrant-corpus", Language: "typescript"},
		{Name: "go/warrant-corpus", Language: "go"},
		{Name: "python/warrant-oracle", Language: "python"},
	}
	fixture := "code/specs/fixtures/warrant-corpus-conformance-v1/"
	for _, input := range []string{fixture + "v2-value.json", fixture + "index.json", fixture + "README.md"} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		want := map[string]bool{"python/warrant-corpus": true, "typescript/warrant-corpus": true, "go/warrant-corpus": true, "python/warrant-oracle": true}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s: got %v, err %v; want the three runners and the oracle", input, got, err)
		}
	}
	for _, input := range []string{
		"code/scripts/warrant_corpus_conformance.py",
		"code/scripts/tests/test_warrant_corpus_conformance.py",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"python/warrant-oracle": true}) {
			t.Errorf("%s: got %v, err %v; want only the oracle", input, got, err)
		}
	}
	for _, input := range []string{
		"code/scripts/warrant_corpus_conformance.pyc",
		"code/scripts/warrant_corpus_conformance.py.bak",
		"code/scripts/tests/test_warrant_corpus_conformance.py~",
		"code/scripts/tests/test_warrant_corpus_conformance_extra.py",
		"code/scripts/warrant_corpus_conformance_v2.py",
		"scripts/warrant_corpus_conformance.py",
		"docs/code/scripts/warrant_corpus_conformance.py",
		"code/specs/fixtures/warrant-corpus-conformance-v10/v2-value.json",
		"code/specs/fixtures/warrant-corpus-conformance-v1",
		"code/specs/fixtures/warrant-corpus-conformance-v2/v2-value.json",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("lookalike %s: got %v, err %v", input, got, err)
		}
	}
}

// VER04r S4: the independent oracle re-derives a corpus from the adopter specs,
// so each spec and the v1 corpus it gates select it, and nothing else does (a
// lookalike path must not).
func TestWarrantOracleInputsSelectOnlyTheOracle(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "python/warrant-corpus", Language: "python"},
		{Name: "python/ct-compare", Language: "python"},
		{Name: "typescript/warrant-corpus", Language: "typescript"},
		{Name: "typescript/ct-compare", Language: "typescript"},
		{Name: "go/warrant-corpus", Language: "go"},
		{Name: "go/ct-compare", Language: "go"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "rust/gf256", Language: "rust"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "rust/x25519", Language: "rust"},
	}
	for _, input := range warrantOraclePaths {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "python")
		if err != nil || !got["python/warrant-oracle"] {
			t.Fatalf("%s did not select the oracle: %v, err %v", input, got, err)
		}
	}
	// A spec the oracle reads selects the oracle and, because every .warrant document
	// does (isWarrantDocument), the grammar guard and (CV2-F13) the crate whose BUILD checks evidence against it; nothing else.
	got, err := repositoryInputConsumersForChange([]string{"code/specs/gf256.warrant"}, packages, "all")
	if err != nil || !reflect.DeepEqual(got, map[string]bool{"python/warrant-oracle": true, "rust/warrant-grammar": true, "rust/gf256": true, "rust/ca-assurance-report": true}) {
		t.Fatalf("gf256 spec: got %v, err %v", got, err)
	}
	for _, input := range []string{
		"code/specs/ct-compare.warrant.bak", "code/specs/fixtures/ct-compare-warrant-v10/corpus.json",
		"code/specs/gf256.warrant/x", "code/specs/zzz.warrant", "code/specs/x25519.warrant~",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || got["python/warrant-oracle"] {
			t.Fatalf("%s selected the oracle: %v, err %v", input, got, err)
		}
	}
}

// A .warrant document anywhere in the repository selects rust/warrant-grammar,
// whose v0_compat test parses and checks every one of them. Without this, a
// PR that adds an invalid document never runs the only test that would catch
// it (#19417-#19474), and a later unrelated PR fails on the stale file.
func TestAnyWarrantDocumentSelectsOnlyTheGrammarGuard(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/ct-compare", Language: "rust"},
		{Name: "python/x", Language: "python"},
	}
	want := map[string]bool{"rust/warrant-grammar": true}
	for _, input := range []string{
		"code/specs/foo.warrant",
		"code/packages/python/x/x.warrant",
		"code/packages/rust/y/y.warrant",
		"code/packages/typescript/z/src/deep/z.warrant",
		"docs/outside-code.warrant",
		"a.warrant",
	} {
		if !isWarrantDocument(input) {
			t.Errorf("%s: not recognised as a Warrant document", input)
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s: got %v, err %v; want only rust/warrant-grammar", input, got, err)
		}
		if got, err := repositoryInputConsumersForChange([]string{input}, packages, "python"); err != nil || len(got) != 0 {
			t.Errorf("%s: language filtering: %v, %v", input, got, err)
		}
	}
	for _, input := range []string{
		"code/specs/foo.warrant.draft",
		"code/packages/python/x/x.warrant.draft",
		"code/specs/foo.warrant.bak",
		"code/specs/foo.warrants",
		"code/specs/.warrant",
		"code/specs/foo.Warrant",
		"code/specs/warrant/readme.md",
		"code/specs/foo.warrant/readme.md",
		`code\specs\foo.warrant`,
	} {
		if isWarrantDocument(input) {
			t.Errorf("%s: wrongly recognised as a Warrant document", input)
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("%s: must select nothing, got %v, err %v", input, got, err)
		}
	}
	// Fail closed when the guard is missing from discovery.
	if _, err := repositoryInputConsumersForChange([]string{"code/specs/foo.warrant"}, packages[1:], "all"); err == nil {
		t.Fatal("missing Warrant guard must fail closed")
	}
}

// The declared glob must agree with the predicate, so the Kiln export keys the
// guard on the same files change detection selects it for.
func TestWarrantDocumentGlobAgreesWithPredicate(t *testing.T) {
	for _, c := range []string{
		"code/specs/foo.warrant", "code/packages/python/x/x.warrant", "a.warrant", "docs/a.warrant",
		"code/specs/foo.warrant.draft", "code/specs/.warrant", "code/specs/foo.Warrant",
		"code/specs/foo.warrant/readme.md", "code/specs/foo.warrants",
	} {
		hit := globmatch.MatchPath(warrantDocumentGlob, c)
		if want := isWarrantDocument(c); hit != want {
			t.Errorf("%q: glob=%v predicate=%v", c, hit, want)
		}
	}
}

// WD-HARN1c: warrant_negctl.py is shared by Warrant grammar, the Board VM
// protocol and IR evidence, and the Python CRC oracle. Its test file is run by
// the three Rust package builds but not by the Python oracle.
func TestNegativeControlCheckerSelectsDeclaredConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/vos-pool-any", Language: "rust"},
		{Name: "rust/vos-pool-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-any", Language: "rust"},
		{Name: "rust/vos-sched-fp-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-rr", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "rust/lzw", Language: "rust"},
		{Name: "rust/wasm-leb128", Language: "rust"},
		{Name: "rust/hash-functions", Language: "rust"},
		{Name: "typescript/test-bootstrap", Language: "typescript"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
	}
	for _, input := range []string{
		"code/scripts/warrant_negctl.py",
		"code/scripts/tests/test_warrant_negctl.py",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		want := map[string]bool{"rust/warrant-grammar": true, "rust/board-vm-protocol": true, "rust/board-vm-ir": true}
		if input == "code/scripts/warrant_negctl.py" {
			want = map[string]bool{
				"rust/warrant-grammar":       true,
				"rust/board-vm-client":       true,
				"rust/board-vm-bluetooth":    true,
				"python/warrant-oracle":      true,
				"typescript/board-vm-client": true,
				"rust/board-vm-protocol":     true,
				"rust/board-vm-ir":           true,
				"rust/vos-pool-any":          true,
				"rust/vos-pool-bitmap":       true,
				"rust/vos-sched-any":         true,
				"rust/vos-sched-fp-bitmap":   true,
				"rust/vos-sched-rr":          true,
			}
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, err %v; want %v", input, got, err, want)
		}
	}
}

func TestD174HelpersSelectOnlyTheirRealConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/vos-sched-fp-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-any", Language: "rust"},
		{Name: "rust/vos-sched-rr", Language: "rust"},
		{Name: "rust/vos-pool-any", Language: "rust"},
		{Name: "rust/vos-pool-bitmap", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "python/warrant-oracle", Language: "python"},
	}
	for _, input := range vosD174Paths {
		if !isVosD174Input(input) || !isWarrantGrammarInput(input) {
			t.Fatalf("D174 path is not registered with its executable test home: %s", input)
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		want := map[string]bool{"rust/warrant-grammar": true, "rust/vos-sched-fp-bitmap": true}
		if input == "code/scripts/warrant_negctl.py" {
			for _, consumer := range []string{"rust/vos-sched-any", "rust/vos-sched-rr", "rust/vos-pool-any", "rust/vos-pool-bitmap"} {
				want[consumer] = true
			}
			want["rust/board-vm-client"] = true
			want["rust/board-vm-bluetooth"] = true
			want["rust/board-vm-protocol"] = true
			want["rust/board-vm-ir"] = true
			want["typescript/board-vm-client"] = true
			want["python/warrant-oracle"] = true
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("%s: got %v, err %v; want %v", input, got, err, want)
		}
		if input == "code/scripts/warrant_negctl.py" {
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, "rust")
			wantRust := map[string]bool{
				"rust/board-vm-client": true, "rust/board-vm-protocol": true, "rust/board-vm-ir": true, "rust/board-vm-bluetooth": true,
				"rust/warrant-grammar": true, "rust/vos-sched-fp-bitmap": true,
				"rust/vos-sched-any": true, "rust/vos-sched-rr": true,
				"rust/vos-pool-any": true, "rust/vos-pool-bitmap": true,
			}
			if err != nil || !reflect.DeepEqual(selected, wantRust) {
				t.Fatalf("%s (rust): got %v, err %v; want %v", input, selected, err, wantRust)
			}
			selected, err = repositoryInputConsumersForChange([]string{input}, packages, "typescript")
			wantTypeScript := map[string]bool{"typescript/board-vm-client": true}
			if err != nil || !reflect.DeepEqual(selected, wantTypeScript) {
				t.Fatalf("%s (typescript): got %v, err %v; want %v", input, selected, err, wantTypeScript)
			}
			selected, err = repositoryInputConsumersForChange([]string{input}, packages, "python")
			wantPython := map[string]bool{"python/warrant-oracle": true}
			if err != nil || !reflect.DeepEqual(selected, wantPython) {
				t.Fatalf("%s (python): got %v, err %v; want %v", input, selected, err, wantPython)
			}
		}
	}
	for _, input := range []string{
		"code/scripts/warrant_prebuilt_extra.py",
		"code/scripts/tests/test_warrant_process_windows.py.bak",
		"code/scripts/sub/warrant_prebuilt.py",
	} {
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Fatalf("lookalike D174 input %s selected %v, err %v", input, got, err)
		}
	}
}

// WD-HARN1c / BT-BUILDLOCAL-1: every BUILD file that calls the shared
// negative-control checker must declare `# needs-toolchain: python`. The rule
// now lives in validator.ValidateNegctlUsersDeclarePython, which
// -validate-build-files runs on every pull request (a package-local BUILD edit
// never selects this program, so a test here alone cannot catch it). This test
// runs that same validator over the real checkout, so build-tool pull requests
// still exercise it. The rule's own cases (variants, comments, lookalikes) are
// unit-tested in internal/validator.
func TestEveryBuildFileUsingTheNegctlCheckerDeclaresPython(t *testing.T) {
	repoRoot := toolchainFixtureRepoRoot(t)
	packages, err := discovery.DiscoverPackagesAllPlatforms(filepath.Join(repoRoot, "code"))
	if err != nil {
		t.Fatal(err)
	}
	if err := validator.ValidateNegctlUsersDeclarePython(repoRoot, packages); err != nil {
		t.Fatal(err)
	}
	// Non-vacuity: warrant-grammar's BUILD runs the checker's own tests, so
	// when that package is in the checkout at least one discovered package
	// uses the checker. (Sparse checkouts without it skip the assertion.)
	if _, err := os.Stat(filepath.Join(repoRoot, "code", "packages", "rust", "warrant-grammar", "BUILD")); err == nil {
		users := 0
		for _, pkg := range packages {
			entries, _ := os.ReadDir(pkg.Path)
			for _, entry := range entries {
				if !strings.HasPrefix(entry.Name(), "BUILD") {
					continue
				}
				if data, err := os.ReadFile(filepath.Join(pkg.Path, entry.Name())); err == nil && strings.Contains(string(data), "warrant_negctl.py") {
					users++
				}
			}
		}
		if users == 0 {
			t.Fatal("no discovered package uses warrant_negctl.py although rust/warrant-grammar exists; the scan is broken")
		}
	}
}
