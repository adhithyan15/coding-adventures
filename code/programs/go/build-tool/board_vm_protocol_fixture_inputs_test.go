package main

import (
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitdiff"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

func expectedBoardVMProtocolRepositoryInputs() []string {
	return []string{
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
		"code/specs/board-vm-protocol.warrant",
		"code/packages/rust/board-vm-protocol/evidence.bindings",
		boardVMCRC16FixtureTree,
		"code/packages/rust/board-vm-protocol/tests/generated/warrant_evidence.rs",
		"code/packages/rust/board-vm-protocol/tests/generated/tables/crc16_singletons.tfv",
		"code/packages/rust/board-vm-protocol/tests/warrant_evidence.rs",
		"code/packages/rust/board-vm-protocol/evidence/test-manifest.json",
		"code/packages/rust/board-vm-protocol/BUILD",
		"code/packages/rust/board-vm-protocol/BUILD_windows",
		"code/scripts/run_board_vm_crc_evidence.py",
		"code/scripts/test_run_board_vm_crc_evidence.py",
		"code/scripts/warrant_negctl.py",
		"code/scripts/tests/test_warrant_negctl.py",
		"code/scripts/check_board_vm_crc_mutant.py",
		"code/scripts/test_board_vm_crc_mutant.py",
	}
}

// Keep this expected list independent of the production selector. If the
// selector widens, tests must not widen their oracle with it.
func expectedJavaBoardVMProtocolInputPaths() []string {
	return []string{
		"code/specs/BVM12-java-board-vm-protocol-foundation.md",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
	}
}

func expectsJavaBoardVMProtocolInput(input string) bool {
	for _, expected := range expectedJavaBoardVMProtocolInputPaths() {
		if input == expected {
			return true
		}
	}
	return false
}

func boardVMProtocolLookalikeInputs() []string {
	return []string{
		boardVMProtocolVectorsPath + ".bak",
		"code/fixtures/board-vm/protocol/v10/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/README.md",
		"code/fixtures/board-vm/protocol/v1/nested/frames.tsv",
		`code\fixtures\board-vm\protocol\v1\frames.tsv`,
		"code/specs/board-vm-protocol.warrant.draft",
		"code/packages/rust/board-vm-protocol/evidence.bindings.bak",
		"code/specs/fixtures/board-vm-crc16-v1x/crc16-singletons.tfv",
		"code/specs/fixtures/board-vm-crc16-v1/../board-vm-crc16-v1x/file.tfv",
		"code/specs/fixtures/board-vm-crc16-v1//nested/file.tfv",
		`code\specs\fixtures\board-vm-crc16-v1\nested\file.tfv`,
		"code/packages/rust/board-vm-protocol/tests/generated/warrant_evidence.rs.bak",
		"code/packages/rust/board-vm-protocol/tests/generated/tables/crc16_singletons.tfv.bak",
		"code/packages/rust/board-vm-protocol/BUILD_unix",
		"code/packages/rust/board-vm-protocol/BUILD_windows.bak",
		"code/scripts/run_board_vm_crc_evidence.py.bak",
		"code/scripts/tests/test_run_board_vm_crc_evidence.py",
		"code/scripts/warrant_negctl.pyc",
		"code/scripts/tests/test_warrant_negctl.pyc",
		"code/scripts/check_board_vm_crc_mutant.pyc",
		"code/scripts/test_board_vm_crc_mutant.py.bak",
	}
}

func TestBoardVMProtocolCorpusSelectsDeclaredConsumers(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/vos-pool-any", Language: "rust"},
		{Name: "rust/vos-pool-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-any", Language: "rust"},
		{Name: "rust/vos-sched-fp-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-rr", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "go/build-tool", Language: "go"},
		{Name: "go/programs/build-tool", Language: "go"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "java/board-vm-protocol", Language: "java"},
		{Name: "csharp/board-vm-protocol", Language: "csharp"},
		{Name: "csharp/board-vm-protocol", Language: "csharp"},
	}
	protocolOnly := map[string]bool{"rust/board-vm-protocol": true}
	allInputs := append([]string(nil), expectedBoardVMProtocolRepositoryInputs()...)
	allInputs = append(allInputs, expectedJavaBoardVMProtocolInputPaths()...)
	seenInputs := make(map[string]bool, len(allInputs))
	for _, input := range allInputs {
		if seenInputs[input] {
			continue
		}
		seenInputs[input] = true

		want := map[string]bool{}
		if containsString(expectedBoardVMProtocolRepositoryInputs(), input) {
			want = protocolOnly
			if input == boardVMProtocolVectorsPath || input == boardVMProtocolReferencePath {
				want = map[string]bool{"rust/board-vm-protocol": true, "typescript/board-vm-client": true}
			}
			if input == "code/specs/board-vm-protocol.warrant" {
				want = map[string]bool{"rust/board-vm-protocol": true, "rust/warrant-grammar": true}
			}
			if input == "code/specs/fixtures/board-vm-crc16-v1/crc16-singletons.tfv" ||
				input == "code/packages/rust/board-vm-protocol/tests/generated/tables/crc16_singletons.tfv" {
				// BVMS-43's repository-wide compatibility test now consumes both the
				// external table and the adopter's embedded table copy.
				want = map[string]bool{"rust/board-vm-protocol": true, "rust/warrant-grammar": true}
			}
			if input == "code/scripts/warrant_negctl.py" {
				// The implementation is shared by the protocol, IR, Bluetooth,
				// Warrant grammar, and Python oracle consumers.
				want = map[string]bool{
					"rust/board-vm-protocol":     true,
					"rust/board-vm-ir":           true,
					"rust/board-vm-bluetooth":    true,
					"rust/board-vm-client":       true,
					"rust/warrant-grammar":       true,
					"rust/vos-pool-any":          true,
					"rust/vos-pool-bitmap":       true,
					"rust/vos-sched-any":         true,
					"rust/vos-sched-fp-bitmap":   true,
					"rust/vos-sched-rr":          true,
					"python/warrant-oracle":      true,
					"typescript/board-vm-client": true,
				}
			}
			if input == "code/scripts/tests/test_warrant_negctl.py" {
				// The test file is input to the three Rust BUILD fronts only.
				want = map[string]bool{"rust/board-vm-protocol": true, "rust/board-vm-ir": true, "rust/warrant-grammar": true}
			}
			if input == "code/scripts/run_board_vm_crc_evidence.py" ||
				input == "code/scripts/check_board_vm_crc_mutant.py" {
				want = map[string]bool{"rust/board-vm-protocol": true, "rust/board-vm-ir": true}
			}
			if input == "code/packages/rust/board-vm-protocol/evidence.bindings" {
				want = map[string]bool{"rust/board-vm-protocol": true, "rust/warrant-grammar": true, "go/programs/build-tool": true}
			}
			if input == "code/packages/rust/board-vm-protocol/tests/generated/warrant_evidence.rs" {
				want = map[string]bool{"rust/board-vm-protocol": true, "rust/warrant-grammar": true}
			}
		}
		if expectsJavaBoardVMProtocolInput(input) {
			withJava := make(map[string]bool, len(want)+1)
			for consumer := range want {
				withJava[consumer] = true
			}
			withJava["java/board-vm-protocol"] = true
			want = withJava
		}
		if expectsCSharpSharedBoardVMInput(input) {
			withCSharp := make(map[string]bool, len(want)+1)
			for consumer := range want {
				withCSharp[consumer] = true
			}
			withCSharp["csharp/board-vm-protocol"] = true
			want = withCSharp
		}
		if isCSharpBoardVMProtocolInput(input) {
			withCSharp := make(map[string]bool, len(want)+1)
			for consumer := range want {
				withCSharp[consumer] = true
			}
			withCSharp["csharp/board-vm-protocol"] = true
			want = withCSharp
		}

		for _, language := range []string{"all", "rust", "go", "python", "typescript", "java", "csharp"} {
			languageWant := map[string]bool{}
			switch language {
			case "all":
				languageWant = want
			case "rust":
				for name := range want {
					if strings.HasPrefix(name, "rust/") {
						languageWant[name] = true
					}
				}
			case "typescript":
				if input == boardVMProtocolVectorsPath || input == boardVMProtocolReferencePath || input == "code/scripts/warrant_negctl.py" {
					languageWant["typescript/board-vm-client"] = true
				}
			case "python":
				if input == "code/scripts/warrant_negctl.py" {
					languageWant["python/warrant-oracle"] = true
				}
			case "go":
				if input == "code/packages/rust/board-vm-protocol/evidence.bindings" {
					languageWant["go/programs/build-tool"] = true
				}
			case "java":
				if expectsJavaBoardVMProtocolInput(input) {
					languageWant["java/board-vm-protocol"] = true
				}
			case "csharp":
				if expectsCSharpSharedBoardVMInput(input) {
					languageWant["csharp/board-vm-protocol"] = true
				}
			}
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(selected, languageWant) {
				t.Errorf("%s (%s) selected %v, err %v; want %v", input, language, selected, err, languageWant)
			}
		}
	}

	// This Rust-only contract is intentionally close to the Java BVM01 Markdown
	// input; it must never be promoted into the Java route.
	if selected, err := repositoryInputConsumersForChange([]string{"code/specs/board-vm-protocol.warrant"}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/board-vm-protocol": true, "rust/warrant-grammar": true}) {
		t.Fatalf("Rust-only Warrant contract selected %v, err %v; want only Rust readers", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{"code/specs/board-vm-protocol.warrant"}, packages, "java"); err != nil || len(selected) != 0 {
		t.Fatalf("Rust-only Warrant contract selected Java readers %v, err %v", selected, err)
	}

	for _, lookalike := range boardVMProtocolLookalikeInputs() {
		if isBoardVMProtocolCorpusInput(lookalike) {
			t.Errorf("source-input predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	for _, treeDescendant := range []string{
		boardVMCRC16FixtureTree + "/crc16-singletons.tfv",
		boardVMCRC16FixtureTree + "/nested/new-table.tfv",
	} {
		if !isBoardVMProtocolCorpusInput(treeDescendant) {
			t.Errorf("CRC fixture tree predicate rejected %q", treeDescendant)
		}
		selected, err := repositoryInputConsumersForChange([]string{treeDescendant}, packages, "all")
		want := protocolOnly
		if containsString(warrantGrammarBoardVMTablePaths, treeDescendant) {
			want = map[string]bool{"rust/board-vm-protocol": true, "rust/warrant-grammar": true}
		}
		if err != nil || !reflect.DeepEqual(selected, want) {
			t.Errorf("tree descendant %q selected %v, err %v; want %v", treeDescendant, selected, err, want)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMProtocolVectorsPath}, packages[1:], "all"); err == nil {
		t.Fatal("fixture-only change without its Rust consumer must fail closed")
	}

	wantInputs := expectedBoardVMProtocolRepositoryInputs()
	if !reflect.DeepEqual(boardVMProtocolEvidencePaths, wantInputs) {
		t.Fatalf("matcher inputs = %v; want exact BVM09/BVM11 paths %v", boardVMProtocolEvidencePaths, wantInputs)
	}
	if got := repositoryInputsForPackage("rust/board-vm-protocol"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("concrete fallback hash inputs = %v; want %v", got, wantInputs)
	}
	wantTypeScriptInputs := []string{
		boardVMProtocolVectorsPath,
		boardVMProtocolReferencePath,
		boardVMResponseExchangesPath,
		boardVMTypeScriptBaseConfigPath,
		boardVMTypeScriptInputControlsPath,
		boardVMTypeScriptInputSupervisorPath,
	}
	if got := repositoryInputsForPackage("typescript/board-vm-client"); !reflect.DeepEqual(got, wantTypeScriptInputs) {
		t.Fatalf("TypeScript fallback hash inputs = %v; want %v", got, wantTypeScriptInputs)
	}
	if got := repositoryInputsByPackage()["typescript/board-vm-client"]; got == nil || !reflect.DeepEqual(got.paths, wantTypeScriptInputs) || len(got.globs) != 0 || got.unknown {
		t.Fatalf("TypeScript Kiln input export = %#v; want exact fixture, config, and helper inputs", got)
	}
	if got := repositoryInputTreesForPackage("rust/board-vm-protocol"); !reflect.DeepEqual(got, boardVMProtocolEvidenceTreePaths) {
		t.Fatalf("protocol tree inputs = %v; want %v", got, boardVMProtocolEvidenceTreePaths)
	}
	exported := repositoryInputsByPackage()["rust/board-vm-protocol"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln input export = %#v; want exact fixture, evidence, and helper paths", exported)
	}
	protocolRow := rowForRepositoryInputConsumer(t, "rust/board-vm-protocol")
	if !reflect.DeepEqual(protocolRow.treePaths, boardVMProtocolEvidenceTreePaths) {
		t.Fatalf("protocol tree classification = %v; want %v", protocolRow.treePaths, boardVMProtocolEvidenceTreePaths)
	}
}

func TestCSharpBoardVMProtocolInputsSelectAndExportExactAuthority(t *testing.T) {
	inputs := repositoryInputsForPackage("csharp/board-vm-protocol")
	wantInputs := []string{
		"code/specs/BVM13-csharp-board-vm-protocol-foundation.md",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		"code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj",
		"code/scripts/board_vm_csharp_sdk_selector.py",
		"code/scripts/tests/test_board_vm_csharp_sdk_selector.py",
		".github/workflows/ci.yml",
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
	}
	if !reflect.DeepEqual(inputs, wantInputs) {
		t.Fatalf("C# static inputs = %v, want %v", inputs, wantInputs)
	}
	packages := []discovery.Package{
		{Name: "csharp/board-vm-protocol", Language: "csharp"},
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "java/board-vm-protocol", Language: "java"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "go/programs/kiln", Language: "go"},
		{Name: "go/programs/build-tool", Language: "go"},
		{Name: "unknown/products", Language: "unknown"},
	}
	for _, input := range inputs {
		want := map[string]bool{"csharp/board-vm-protocol": true}
		if input == boardVMCSharpBVM13Path {
			want["unknown/products"] = true
		}
		if input == boardVMCSharpBVM01Path || input == boardVMCSharpBVM09Path ||
			input == boardVMProtocolVectorsPath || input == boardVMProtocolReferencePath {
			want["java/board-vm-protocol"] = true
		}
		if input == boardVMProtocolVectorsPath || input == boardVMProtocolReferencePath {
			want["rust/board-vm-protocol"] = true
			want["typescript/board-vm-client"] = true
		} else if input == boardVMCSharpWorkflowPath {
			want["go/programs/kiln"] = true
			want["go/programs/build-tool"] = true
		}
		got, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s selected %v, err %v; want %v", input, got, err, want)
		}
		got, err = repositoryInputConsumersForChange([]string{input}, packages, "csharp")
		if err != nil || !reflect.DeepEqual(got, map[string]bool{"csharp/board-vm-protocol": true}) {
			t.Errorf("%s (csharp) selected %v, err %v", input, got, err)
		}
	}
	for _, source := range []string{
		"code/packages/csharp/test-bootstrap/L0/Runner.cs",
		"code/packages/csharp/test-bootstrap/Pbt/Runner.cS",
		"code/packages/csharp/test-bootstrap/src/Nested/Type.Cs",
	} {
		if !isCSharpTestBootstrapSource(source) {
			t.Errorf("C# test-bootstrap source %q was not selected", source)
		}
	}
	for _, excluded := range []string{
		"code/packages/csharp/test-bootstrap/tests/Excluded.cs",
		"code/packages/csharp/test-bootstrap/cli/Excluded.cs",
		"code/packages/csharp/test-bootstrap/BIN/Excluded.CS",
		"code/packages/csharp/test-bootstrap/obj/Excluded.cs",
		"code/packages/csharp/test-bootstrap/.hidden/Excluded.cs",
		"code/packages/csharp/test-bootstrap/L0/Runner.cs.bak",
		"code/packages/csharp/test-bootstrap/L0\\Runner.cs",
		"code/packages/csharp/test-bootstrap/L0/../L0/Runner.cs",
	} {
		if isCSharpTestBootstrapSource(excluded) {
			t.Errorf("C# test-bootstrap matcher accepted excluded path %q", excluded)
		}
	}
	for _, lookalike := range []string{
		boardVMCSharpBVM13Path + ".bak",
		"code/specs/BVM130-csharp-board-vm-protocol-foundation.md",
		boardVMCSharpSdkSelectorPath + ".bak",
		boardVMCSharpWorkflowPath + ".bak",
		"code/packages/csharp/test-bootstrap/L0/Runner.cs.bak",
		"code/packages/csharp/test-bootstrap/../test-bootstrap/L0/Runner.cs",
	} {
		got, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, got, err)
		}
	}
	exported := repositoryInputsByPackage()["csharp/board-vm-protocol"]
	wantGlobs := []string{
		"code/packages/csharp/test-bootstrap/**/*.cs",
		"code/packages/csharp/test-bootstrap/**/*.cS",
		"code/packages/csharp/test-bootstrap/**/*.Cs",
		"code/packages/csharp/test-bootstrap/**/*.CS",
	}
	if exported == nil || !reflect.DeepEqual(exported.paths, inputs) || !reflect.DeepEqual(exported.globs, wantGlobs) || exported.unknown {
		t.Fatalf("C# Kiln export = %#v; want exact static paths and source globs", exported)
	}
	if got := repositoryInputsForPackage("go/board-vm-client"); got != nil {
		t.Fatalf("absent Go Board VM consumer was registered with inputs %v", got)
	}
	if _, exists := repositoryInputsByPackage()["go/board-vm-client"]; exists {
		t.Fatal("absent Go Board VM consumer was registered in the input authority")
	}
	withoutCSharp := make([]discovery.Package, 0, len(packages)-1)
	for _, pkg := range packages {
		if pkg.Name != "csharp/board-vm-protocol" {
			withoutCSharp = append(withoutCSharp, pkg)
		}
	}
	for _, input := range append(append([]string(nil), inputs...), "code/packages/csharp/test-bootstrap/L0/Runner.cs") {
		if _, err := repositoryInputConsumersForChange([]string{input}, withoutCSharp, "all"); err == nil || !strings.Contains(err.Error(), `consumer "csharp/board-vm-protocol"`) {
			t.Errorf("%s without C# consumer error = %v; want precise missing C# consumer", input, err)
		}
	}
}

func TestCSharpBoardVMProtocolGraphAndSavedPlanKeepBootstrapInputsExact(t *testing.T) {
	sourceRoot, err := filepath.Abs("../../../..")
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	for _, input := range []string{
		"code/packages/csharp/board-vm-protocol",
		"code/packages/csharp/test-bootstrap",
		"code/specs/BVM13-csharp-board-vm-protocol-foundation.md",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		"code/scripts/board_vm_csharp_sdk_selector.py",
		"code/scripts/tests/test_board_vm_csharp_sdk_selector.py",
		".github/workflows/ci.yml",
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
	} {
		copyCSharpGraphInput(t, sourceRoot, root, input)
	}
	packageRoot := filepath.Join(root, "code", "packages", "csharp", "board-vm-protocol")
	packageBuild, err := os.ReadFile(filepath.Join(packageRoot, "BUILD"))
	if err != nil {
		t.Fatal(err)
	}
	packageBuildWindows, err := os.ReadFile(filepath.Join(packageRoot, "BUILD_windows"))
	if err != nil {
		t.Fatal(err)
	}
	packageTestProject, err := os.ReadFile(filepath.Join(packageRoot, "tests", "CodingAdventures.BoardVmProtocol.Tests", "CodingAdventures.BoardVmProtocol.Tests.csproj"))
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(packageTestProject), `ProjectReference Include="../../../test-bootstrap/CodingAdventures.TestBootstrap.csproj"`) {
		t.Fatal("C# test project lost its real test-bootstrap ProjectReference")
	}
	if strings.Contains(string(packageBuild), "build-tool: deps=csharp/test-bootstrap") ||
		strings.Count(string(packageBuild), "--artifacts-path ./obj/.build/bvm13") != 2 ||
		strings.Contains(string(packageBuildWindows), "build-tool: deps=csharp/test-bootstrap") ||
		strings.Count(string(packageBuildWindows), "--artifacts-path ./obj/.build/bvm13") != 2 {
		t.Fatal("C# BUILD fronts must avoid a broad resolver edge and isolate their SDK artifacts")
	}
	allPackages, err := discovery.DiscoverPackagesAllPlatforms(filepath.Join(root, "code"))
	if err != nil {
		t.Fatal(err)
	}
	packages := make([]discovery.Package, 0, 2)
	for _, pkg := range allPackages {
		if pkg.Language == "csharp" {
			if len(pkg.BuildCommands) == 0 {
				t.Fatalf("discovered C# package %s has no BUILD commands", pkg.Name)
			}
			packages = append(packages, pkg)
		}
	}
	if len(packages) != 2 || packages[0].Name != "csharp/board-vm-protocol" || packages[1].Name != "csharp/test-bootstrap" {
		t.Fatalf("discovered C# packages = %#v; want protocol and test-bootstrap", packages)
	}
	graph, triggers, err := resolver.ResolveWithTestTriggersAgainst(packages, packages)
	if err != nil {
		t.Fatal(err)
	}
	if graph.HasEdge("csharp/test-bootstrap", "csharp/board-vm-protocol") ||
		graph.HasEdge("csharp/board-vm-protocol", "csharp/test-bootstrap") {
		t.Fatal("C# test-bootstrap metadata created a broad graph edge")
	}
	for _, changed := range []struct {
		path string
		want bool
	}{
		{"code/packages/csharp/board-vm-protocol/BoardVmCodec.cs", true},
		{"code/packages/csharp/test-bootstrap/L0/Runner.cs", true},
		{"code/packages/csharp/test-bootstrap/tests/Excluded.cs", false},
		{"code/packages/csharp/test-bootstrap/cli/Excluded.cs", false},
		{"code/packages/csharp/test-bootstrap/bin/Debug/Excluded.cs", false},
		{"code/packages/csharp/test-bootstrap/obj/Debug/Excluded.cs", false},
		{"code/packages/csharp/test-bootstrap/.hidden/Excluded.cs", false},
		{"code/packages/csharp/test-bootstrap/L0/Runner.cs.bak", false},
		{"code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj.bak", false},
	} {
		fullPath := filepath.Join(root, filepath.FromSlash(changed.path))
		if err := os.MkdirAll(filepath.Dir(fullPath), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(fullPath, []byte("source input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		statuses := gitdiff.ChangeStatuses{changed.path: 'M'}
		roots, local, err := selectPackageRoots([]string{changed.path}, statuses, packages, root, "linux", "all")
		if err != nil {
			t.Fatalf("select root for %s: %v", changed.path, err)
		}
		consumers, err := repositoryInputConsumersForChange([]string{changed.path}, packages, "all")
		if err != nil {
			t.Fatalf("select repository-input consumers for %s: %v", changed.path, err)
		}
		affected := affectedForGraphWithTriggers(graph, triggers, roots, nil, false)
		affected = withRepositoryInputConsumers(graph, affected, consumers)
		affected = withPackageLocalChanges(graph, affected, local)
		affected = expandAffectedSetWithPrereqs(graph, affected)
		planPath := filepath.Join(root, "saved-plan-"+strings.ReplaceAll(changed.path, "/", "_")+".json")
		if code := emitBuildPlanAgainst(nil, packages, graph, affected, roots, []string{changed.path}, statuses,
			false, nil, "origin/main", root, planPath, false, 0, false, false, "", "all"); code != 0 {
			t.Fatalf("emitBuildPlanAgainst(%s) returned %d", changed.path, code)
		}
		saved, err := plan.Read(planPath)
		if err != nil {
			t.Fatalf("read saved plan for %s: %v", changed.path, err)
		}
		if saved.Force {
			t.Fatalf("saved plan for %s incorrectly enables force", changed.path)
		}
		if saved.AffectedPackages == nil || saved.PlatformOverrides == nil {
			t.Fatalf("saved plan for %s omitted explicit affected/platform state", changed.path)
		}
		selected := containsPackageNameInPlan(saved.AffectedPackages, "csharp/board-vm-protocol")
		if selected != changed.want {
			t.Errorf("saved plan for %s selects C# package=%t, want %t; affected=%v", changed.path, selected, changed.want, saved.AffectedPackages)
		}
		for _, goos := range []string{"linux", "darwin", "windows"} {
			state, ok := saved.PlatformOverrides[goos]
			if !ok || state.AffectedPackages == nil {
				t.Errorf("saved plan for %s omitted explicit %s state", changed.path, goos)
				continue
			}
			platformSelected := containsPackageNameInPlan(state.AffectedPackages, "csharp/board-vm-protocol")
			if platformSelected != changed.want {
				t.Errorf("saved plan for %s selects C# package on %s=%t, want %t", changed.path, goos, platformSelected, changed.want)
			}
		}
	}
}

func copyCSharpGraphInput(t *testing.T, sourceRoot, targetRoot, input string) {
	t.Helper()
	source := filepath.Join(sourceRoot, filepath.FromSlash(input))
	target := filepath.Join(targetRoot, filepath.FromSlash(input))
	info, err := os.Lstat(source)
	if err != nil {
		t.Fatal(err)
	}
	if !info.IsDir() {
		contents, err := os.ReadFile(source)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.MkdirAll(filepath.Dir(target), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(target, contents, info.Mode().Perm()); err != nil {
			t.Fatal(err)
		}
		return
	}
	var copiedBytes int64
	var copiedFiles int
	err = filepath.WalkDir(source, func(path string, entry os.DirEntry, walkErr error) error {
		if walkErr != nil {
			return walkErr
		}
		rel, err := filepath.Rel(sourceRoot, path)
		if err != nil {
			return err
		}
		out := filepath.Join(targetRoot, rel)
		if entry.IsDir() {
			if path != source && (entry.Name() == "bin" || entry.Name() == "obj") {
				return filepath.SkipDir
			}
			return os.MkdirAll(out, 0o755)
		}
		if entry.Type()&os.ModeSymlink != 0 {
			return fmt.Errorf("refusing symlink in C# graph fixture: %s", path)
		}
		contents, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		copiedFiles++
		copiedBytes += int64(len(contents))
		if copiedFiles > 10_000 || copiedBytes > 4*1024*1024 {
			return fmt.Errorf("C# graph fixture exceeds bounded copy limit")
		}
		if err := os.MkdirAll(filepath.Dir(out), 0o755); err != nil {
			return err
		}
		return os.WriteFile(out, contents, 0o644)
	})
	if err != nil {
		t.Fatal(err)
	}
}

func containsPackageNameInPlan(packages []string, name string) bool {
	for _, packageName := range packages {
		if packageName == name {
			return true
		}
	}
	return false
}

func expectsCSharpSharedBoardVMInput(input string) bool {
	switch input {
	case boardVMCSharpBVM01Path, boardVMCSharpBVM09Path,
		boardVMProtocolVectorsPath, boardVMProtocolReferencePath:
		return true
	default:
		return false
	}
}

func TestBoardVMResponseExchangeFixtureSelectsHighLevelClients(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "go/board-vm-client", Language: "go"},
		{Name: "java/board-vm-protocol", Language: "java"},
	}
	want := map[string]bool{
		"rust/board-vm-client":       true,
		"typescript/board-vm-client": true,
	}
	for language, expected := range map[string]map[string]bool{
		"all":        want,
		"rust":       {"rust/board-vm-client": true},
		"typescript": {"typescript/board-vm-client": true},
		"go":         {},
		"java":       {},
	} {
		selected, err := repositoryInputConsumersForChange([]string{boardVMResponseExchangesPath}, packages, language)
		if err != nil || !reflect.DeepEqual(selected, expected) {
			t.Errorf("%s selected %v, err %v; want %v", language, selected, err, expected)
		}
	}
	for _, lookalike := range []string{
		boardVMResponseExchangesPath + ".bak",
		"code/fixtures/board-vm/protocol/v10/response-exchanges.tsv",
		"code/fixtures/board-vm/protocol/v1/nested/response-exchanges.tsv",
		`code\fixtures\board-vm\protocol\v1\response-exchanges.tsv`,
	} {
		if isBoardVMResponseExchangeInput(lookalike) {
			t.Errorf("response-exchange predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMResponseExchangesPath}, packages[2:], "all"); err == nil {
		t.Fatal("fixture-only change without Rust consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMResponseExchangesPath}, packages[:2], "typescript"); err == nil {
		t.Fatal("TypeScript-filtered fixture change without TypeScript consumer must fail closed")
	}
	wantRustClientInputs := []string{
		boardVMResponseExchangesPath,
		boardVMClientResetControlsPath,
		boardVMClientResetControlsTestPath,
		"code/scripts/board_vm_client_reset_metadata.py",
		"code/scripts/tests/test_board_vm_client_reset_metadata.py",
		"code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json",
		boardVMTypeScriptInputSupervisorPath,
		boardVMClientRustCargoConfigPath,
	}
	if got := repositoryInputsForPackage("rust/board-vm-client"); !reflect.DeepEqual(got, wantRustClientInputs) {
		t.Fatalf("Rust client fallback inputs = %v; want %v", got, wantRustClientInputs)
	}
	exported := repositoryInputsByPackage()["rust/board-vm-client"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantRustClientInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Rust client exported inputs = %#v; want %v", exported, wantRustClientInputs)
	}
	wantJavaInputs := []string{
		"code/specs/BVM12-java-board-vm-protocol-foundation.md",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		boardVMProtocolVectorsPath,
		boardVMProtocolReferencePath,
	}
	if got := repositoryInputsForPackage("java/board-vm-protocol"); !reflect.DeepEqual(got, wantJavaInputs) {
		t.Fatalf("Java codec fallback inputs = %v; want BVM01 inputs only", got)
	}
	exported = repositoryInputsByPackage()["java/board-vm-protocol"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantJavaInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Java codec exported inputs = %#v; want BVM01 inputs only", exported)
	}
}

func TestBoardVMBluetoothWriteControlsSelectDeclaredConsumer(t *testing.T) {
	// Independent contract pin: do not derive these from the production routing
	// slice, or removing a declared input could silently shrink this test.
	wantBluetoothInputs := []string{
		".cargo/config.toml",
		"code/packages/rust/.cargo/config.toml",
		"code/packages/rust/Cargo.lock",
		"code/packages/rust/Cargo.toml",
		"code/packages/rust/board-vm-bluetooth/BUILD",
		"code/scripts/board_vm_bluetooth_write_controls.py",
		"code/scripts/tests/test_board_vm_bluetooth_write_controls.py",
		"code/scripts/warrant_negctl.py",
	}
	if got := repositoryInputsForPackage("rust/board-vm-bluetooth"); !reflect.DeepEqual(got, wantBluetoothInputs) {
		t.Fatalf("Bluetooth controller inputs = %v; want independently pinned %v", got, wantBluetoothInputs)
	}
	bluetoothPackageInventory := []discovery.Package{{Name: "rust/board-vm-bluetooth", Language: "rust"}}
	for _, consumer := range repositoryInputConsumers {
		bluetoothPackageInventory = append(bluetoothPackageInventory, discovery.Package{Name: consumer.name, Language: consumer.language})
	}
	for _, input := range wantBluetoothInputs {
		selected, err := repositoryInputConsumersForChange([]string{input}, bluetoothPackageInventory, "all")
		if err != nil || !selected["rust/board-vm-bluetooth"] {
			t.Errorf("independent input %s selected %v, err %v; want Bluetooth consumer", input, selected, err)
		}
	}
}

func TestBoardVMProtocolAndIRDirectInputHashesStayScoped(t *testing.T) {
	root := t.TempDir()
	allFiles := append(
		repositoryFileInputsExcludingTrees(boardVMIREvidencePaths, boardVMIREvidenceTreePaths),
		repositoryFileInputsExcludingTrees(boardVMProtocolEvidencePaths, boardVMProtocolEvidenceTreePaths)...,
	)
	seen := make(map[string]bool)
	for _, input := range allFiles {
		if seen[input] {
			continue
		}
		seen[input] = true
		writeBoardVMHashFixture(t, root, input, []byte("stable evidence input\n"))
	}
	for _, tree := range append(append([]string{}, boardVMIREvidenceTreePaths...), boardVMProtocolEvidenceTreePaths...) {
		writeBoardVMHashFixture(t, root, tree+"/fixture", []byte("stable tree input\n"))
	}
	protocolRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-protocol")
	irRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-ir")
	writeBoardVMHashFixture(t, root, "code/packages/rust/board-vm-protocol/src/lib.rs", []byte("pub fn protocol_probe() {}\n"))
	writeBoardVMHashFixture(t, root, "code/packages/rust/board-vm-ir/src/lib.rs", []byte("pub fn ir_probe() {}\n"))
	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust", Path: protocolRoot},
		{Name: "rust/board-vm-ir", Language: "rust", Path: irRoot},
	}
	byName := map[string]discovery.Package{}
	for _, pkg := range packages {
		byName[pkg.Name] = pkg
	}
	hash := func(name string) string {
		t.Helper()
		got, err := hashPackageWithRepositoryInputs(byName[name], root, hasher.HashPackage)
		if err != nil {
			t.Fatalf("hash %s: %v", name, err)
		}
		return got
	}

	protocolOnly := []string{
		"code/packages/rust/board-vm-protocol/src/lib.rs",
		"code/packages/rust/board-vm-protocol/evidence/test-manifest.json",
		"code/scripts/test_run_board_vm_crc_evidence.py",
		"code/scripts/test_board_vm_crc_mutant.py",
	}
	for _, input := range protocolOnly {
		var selected map[string]bool
		var err error
		if input == "code/packages/rust/board-vm-protocol/src/lib.rs" {
			selected, err = changedPackageRootsForPlatformAndLanguage([]string{input}, packages, root, "linux", "rust")
			if err != nil || !selected["rust/board-vm-protocol"] || selected["rust/board-vm-ir"] {
				t.Fatalf("package-source selection for %s = %v, err %v; want protocol only", input, selected, err)
			}
			consumers, consumerErr := repositoryInputConsumersForChange([]string{input}, packages, "all")
			if consumerErr != nil || consumers["rust/board-vm-ir"] {
				t.Fatalf("direct repository-input consumers for protocol source %s = %v, err %v; want no IR direct match", input, consumers, consumerErr)
			}
		} else {
			selected, err = repositoryInputConsumersForChange([]string{input}, packages, "all")
		}
		if err != nil || !selected["rust/board-vm-protocol"] || selected["rust/board-vm-ir"] {
			t.Fatalf("direct selection for %s = %v, err %v; want protocol only", input, selected, err)
		}
		beforeProtocol, beforeIR := hash("rust/board-vm-protocol"), hash("rust/board-vm-ir")
		path := filepath.Join(root, filepath.FromSlash(input))
		before, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, append(before, []byte("changed\n")...), 0o644); err != nil {
			t.Fatal(err)
		}
		if got := hash("rust/board-vm-protocol"); got == beforeProtocol {
			t.Errorf("protocol hash did not change for direct input %s", input)
		}
		if got := hash("rust/board-vm-ir"); got != beforeIR {
			t.Errorf("IR hash changed for protocol-only direct input %s", input)
		}
	}

	for _, input := range []string{"code/scripts/run_board_vm_crc_evidence.py", "code/scripts/check_board_vm_crc_mutant.py"} {
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		want := map[string]bool{"rust/board-vm-protocol": true, "rust/board-vm-ir": true}
		if err != nil || !reflect.DeepEqual(selected, want) {
			t.Fatalf("direct selection for shared helper %s = %v, err %v; want %v", input, selected, err, want)
		}
		beforeProtocol, beforeIR := hash("rust/board-vm-protocol"), hash("rust/board-vm-ir")
		path := filepath.Join(root, filepath.FromSlash(input))
		before, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, append(before, []byte("changed\n")...), 0o644); err != nil {
			t.Fatal(err)
		}
		if got := hash("rust/board-vm-protocol"); got == beforeProtocol {
			t.Errorf("protocol hash did not change for shared helper %s", input)
		}
		if got := hash("rust/board-vm-ir"); got == beforeIR {
			t.Errorf("IR hash did not change for shared helper %s", input)
		}
	}
}

func writeBoardVMHashFixture(t *testing.T, root, input string, contents []byte) {
	t.Helper()
	path := filepath.Join(root, filepath.FromSlash(input))
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, contents, 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestBoardVMProtocolCorpusInputsChangeTheConsumerHash(t *testing.T) {
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "rust", "board-vm-protocol")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker.rs"), []byte("// package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	inputs := expectedBoardVMProtocolRepositoryInputs()
	if got := repositoryInputsForPackage("rust/board-vm-protocol"); !reflect.DeepEqual(got, inputs) {
		t.Fatalf("concrete repository hash inputs = %v; want %v", got, inputs)
	}
	trees := repositoryInputTreesForPackage("rust/board-vm-protocol")
	files := repositoryFileInputsExcludingTrees(inputs, trees)
	for _, input := range files {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, tree := range trees {
		treeRoot := filepath.Join(root, filepath.FromSlash(tree))
		if err := os.MkdirAll(filepath.Join(treeRoot, "nested"), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(treeRoot, "initial.tfv"), []byte("initial tree\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(treeRoot, "nested", "initial.tfv"), []byte("initial nested tree\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/board-vm-protocol", Language: "rust", Path: packageRoot}
	for _, input := range files {
		before, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		if before == after {
			t.Errorf("editing declared source input %s did not change the Rust package hash", input)
		}
	}
	for _, tree := range trees {
		before, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(root, filepath.FromSlash(tree), "nested", "initial.tfv")
		if err := os.WriteFile(path, []byte("changed nested tree\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		if before == after {
			t.Errorf("editing nested tree source %s did not change the Rust package hash", path)
		}
		before = after
		if err := os.WriteFile(filepath.Join(root, filepath.FromSlash(tree), "added.tfv"), []byte("new tree member\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err = hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		if before == after {
			t.Errorf("adding tree source under %s did not change the Rust package hash", tree)
		}
	}

	for _, lookalike := range boardVMProtocolLookalikeInputs() {
		// A literal backslash in a Git path is a distinct non-match on every
		// host, but filepath.FromSlash interprets it as a separator on Windows
		// and aliases the registered slash path. Its selector behavior is
		// covered above; do not model it as a distinct filesystem file here.
		if strings.Contains(lookalike, `\`) || filepath.ToSlash(filepath.Clean(filepath.FromSlash(lookalike))) != lookalike {
			continue
		}
		path := filepath.Join(root, filepath.FromSlash(lookalike))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("lookalike before\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		before, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("lookalike after\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		if before != after {
			t.Errorf("lookalike input %s changed the Rust package hash", lookalike)
		}
	}
}
func TestBoardVMTypeScriptInputControlsSelectOnlyTypeScriptConsumer(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/vos-pool-any", Language: "rust"},
		{Name: "rust/vos-pool-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-any", Language: "rust"},
		{Name: "rust/vos-sched-fp-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-rr", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "typescript/game-input-frame", Language: "typescript"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "go/build-tool", Language: "go"},
		{Name: "rust/vos-sched-fp-bitmap", Language: "rust"},
	}
	for _, testCase := range []struct {
		input  string
		all    map[string]bool
		rust   map[string]bool
		python map[string]bool
	}{
		{
			input:  boardVMTypeScriptInputControlsPath,
			all:    map[string]bool{"typescript/board-vm-client": true},
			rust:   map[string]bool{},
			python: map[string]bool{},
		},
		{
			input: boardVMTypeScriptBaseConfigPath,
			all: map[string]bool{
				"typescript/board-vm-client":  true,
				"typescript/game-input-frame": true,
			},
			rust:   map[string]bool{},
			python: map[string]bool{},
		},
		{
			input: boardVMTypeScriptInputSupervisorPath,
			all: map[string]bool{
				"typescript/board-vm-client": true,
				"rust/warrant-grammar":       true,
				"rust/board-vm-bluetooth":    true,
				"rust/board-vm-protocol":     true,
				"rust/board-vm-ir":           true,
				"rust/board-vm-client":       true,
				"python/warrant-oracle":      true,
				"rust/vos-pool-any":          true,
				"rust/vos-pool-bitmap":       true,
				"rust/vos-sched-any":         true,
				"rust/vos-sched-fp-bitmap":   true,
				"rust/vos-sched-rr":          true,
			},
			rust: map[string]bool{
				"rust/warrant-grammar":     true,
				"rust/board-vm-bluetooth":  true,
				"rust/board-vm-protocol":   true,
				"rust/board-vm-ir":         true,
				"rust/vos-pool-any":        true,
				"rust/vos-pool-bitmap":     true,
				"rust/vos-sched-any":       true,
				"rust/vos-sched-fp-bitmap": true,
				"rust/vos-sched-rr":        true,
				"rust/board-vm-client":     true,
			},
			python: map[string]bool{"python/warrant-oracle": true},
		},
	} {
		input := testCase.input
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !reflect.DeepEqual(selected, testCase.all) {
			t.Errorf("%s (all) selected %v, err %v; want %v", input, selected, err, testCase.all)
		}
		selected, err = repositoryInputConsumersForChange([]string{input}, packages, "typescript")
		wantTypeScript := map[string]bool{"typescript/board-vm-client": true}
		if input == boardVMTypeScriptBaseConfigPath {
			wantTypeScript["typescript/game-input-frame"] = true
		}
		if err != nil || !reflect.DeepEqual(selected, wantTypeScript) {
			t.Errorf("%s (typescript) selected %v, err %v; want %v", input, selected, err, wantTypeScript)
		}
		selected, err = repositoryInputConsumersForChange([]string{input}, packages, "rust")
		if err != nil || !reflect.DeepEqual(selected, testCase.rust) {
			t.Errorf("%s (rust) selected %v, err %v; want %v", input, selected, err, testCase.rust)
		}
		selected, err = repositoryInputConsumersForChange([]string{input}, packages, "python")
		if err != nil || !reflect.DeepEqual(selected, testCase.python) {
			t.Errorf("%s (python) selected %v, err %v; want %v", input, selected, err, testCase.python)
		}
	}
	for _, lookalike := range []string{
		boardVMTypeScriptBaseConfigPath + ".bak",
		boardVMTypeScriptInputControlsPath + ".bak",
		"code/scripts/nested/board_vm_typescript_input_controls.py",
		`code\scripts\board_vm_typescript_input_controls.py`,
	} {
		if isBoardVMTypeScriptInputControl(lookalike) {
			t.Errorf("TypeScript input-control predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMTypeScriptInputControlsPath}, packages[:1], "typescript"); err == nil {
		t.Fatal("TypeScript input-control change without its declared consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMTypeScriptBaseConfigPath}, packages[:2], "typescript"); err == nil {
		t.Fatal("shared TypeScript config change without its declared consumers must fail closed")
	}
	warrantInputs := repositoryInputsByPackage()["rust/warrant-grammar"]
	foundSupervisor := false
	if warrantInputs != nil {
		for _, input := range warrantInputs.paths {
			if input == boardVMTypeScriptInputSupervisorPath {
				foundSupervisor = true
				break
			}
		}
	}
	if !foundSupervisor {
		t.Fatal("shared supervisor source is missing from the Warrant consumer's exported build inputs")
	}
}

func TestBoardVMBluetoothUniqueScriptRegistrationOmissionIsDetected(t *testing.T) {
	const uniqueScript = "code/scripts/board_vm_bluetooth_write_controls.py"
	// This path is deliberately unique to the BLE controller; unlike Cargo
	// manifests/config, another package's global route cannot mask its removal.
	original := append([]string(nil), boardVMBluetoothWriteControlPaths...)
	defer func() { boardVMBluetoothWriteControlPaths = original }()

	root := canonicalBluetoothTempDir(t)
	packageRoot := filepath.Join(root, "code/packages/rust/board-vm-bluetooth")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker"), []byte("package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, input := range boardVMBluetoothWriteControlPaths {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("baseline input\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{
		Name: "rust/board-vm-bluetooth", Language: "rust", Path: packageRoot,
	}
	baselineHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatal(err)
	}
	scriptPath := filepath.Join(root, filepath.FromSlash(uniqueScript))
	if err := os.WriteFile(scriptPath, []byte("controller changed once\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	registeredChangeHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatal(err)
	}
	if registeredChangeHash == baselineHash {
		t.Fatal("production hasher omitted the unique external control script")
	}

	// Apply the narrow omission mutant to the production route data. Both the
	// actual selector and production hash dispatcher must now miss this script.
	boardVMBluetoothWriteControlPaths = make([]string, 0, len(original)-1)
	for _, input := range original {
		if input != uniqueScript {
			boardVMBluetoothWriteControlPaths = append(boardVMBluetoothWriteControlPaths, input)
		}
	}
	selected, selectErr := repositoryInputConsumersForChange([]string{uniqueScript}, []discovery.Package{pkg}, "all")
	mutantHash, hashErr := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if selectErr != nil || selected[pkg.Name] {
		// A passing test under the mutant means the selector omission escaped.
		t.Fatalf("omission control not detected by actual selector: selected=%v err=%v", selected, selectErr)
	}
	if hashErr != nil {
		t.Fatal(hashErr)
	}
	if err := os.WriteFile(scriptPath, []byte("controller changed twice\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterOmittedMutationHash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
	if err != nil {
		t.Fatal(err)
	}
	if afterOmittedMutationHash != mutantHash {
		t.Fatalf("omission mutant did not remove script from actual hash: before=%s after=%s", mutantHash, afterOmittedMutationHash)
	}
}

func TestBoardVMResetControlsSelectAndHashRustClient(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "rust/fixed-point", Language: "rust"},
		{Name: "rust/game-clock", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/warrant-ir", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "rust/vos-pool-any", Language: "rust"},
		{Name: "rust/vos-pool-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-any", Language: "rust"},
		{Name: "rust/vos-sched-fp-bitmap", Language: "rust"},
		{Name: "rust/vos-sched-rr", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "typescript/game-input-frame", Language: "typescript"},
		{Name: "go/build-tool", Language: "go"},
	}
	wantInputs := []string{
		boardVMResponseExchangesPath,
		boardVMClientResetControlsPath,
		boardVMClientResetControlsTestPath,
		"code/scripts/board_vm_client_reset_metadata.py",
		"code/scripts/tests/test_board_vm_client_reset_metadata.py",
		"code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json",
		boardVMTypeScriptInputSupervisorPath,
		boardVMClientRustCargoConfigPath,
	}
	for _, input := range wantInputs {
		all, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil {
			t.Fatalf("select %s (all): %v", input, err)
		}
		rust, err := repositoryInputConsumersForChange([]string{input}, packages, "rust")
		if err != nil || !rust["rust/board-vm-client"] {
			t.Errorf("%s (rust) selected %v, err %v", input, rust, err)
		}
		if !all["rust/board-vm-client"] {
			t.Errorf("%s did not select rust/board-vm-client: %v", input, all)
		}
		if input != boardVMResponseExchangesPath && input != boardVMTypeScriptInputSupervisorPath && input != boardVMClientRustCargoConfigPath && len(all) != 1 {
			t.Errorf("client-only input %s selected unrelated consumers: %v", input, all)
		}
		if input == boardVMTypeScriptInputSupervisorPath {
			wantAll := map[string]bool{
				"rust/board-vm-client": true, "rust/warrant-grammar": true,
				"rust/board-vm-bluetooth": true,
				"rust/board-vm-protocol":  true, "rust/board-vm-ir": true,
				"rust/vos-pool-any": true, "rust/vos-pool-bitmap": true,
				"rust/vos-sched-any": true, "rust/vos-sched-fp-bitmap": true,
				"rust/vos-sched-rr": true, "python/warrant-oracle": true,
				"typescript/board-vm-client": true,
			}
			if !reflect.DeepEqual(all, wantAll) {
				t.Errorf("shared supervisor selected %v; want all direct consumers %v", all, wantAll)
			}
			wantRust := map[string]bool{
				"rust/board-vm-client": true, "rust/warrant-grammar": true,
				"rust/board-vm-bluetooth": true,
				"rust/board-vm-protocol":  true, "rust/board-vm-ir": true,
				"rust/vos-pool-any": true, "rust/vos-pool-bitmap": true,
				"rust/vos-sched-any": true, "rust/vos-sched-fp-bitmap": true,
				"rust/vos-sched-rr": true,
			}
			if !reflect.DeepEqual(rust, wantRust) {
				t.Errorf("shared supervisor (rust) selected %v; want %v", rust, wantRust)
			}
		}
		if input == boardVMClientRustCargoConfigPath {
			for _, name := range []string{
				"rust/board-vm-client",
				"rust/board-vm-bluetooth",
				"rust/fixed-point",
				"rust/game-clock",
				"rust/ca-assurance-report",
				"rust/warrant-ir",
				"typescript/game-input-frame",
				"python/warrant-oracle",
			} {
				if !all[name] {
					t.Errorf("shared Rust Cargo config did not select %s: %v", name, all)
				}
			}
			if len(all) != 8 {
				t.Errorf("shared Rust Cargo config selected %d consumers, want eight: %v", len(all), all)
			}
		}
		if input == boardVMClientRustCargoConfigPath {
			wantRust := map[string]bool{
				"rust/board-vm-client":     true,
				"rust/board-vm-bluetooth":  true,
				"rust/fixed-point":         true,
				"rust/game-clock":          true,
				"rust/ca-assurance-report": true,
				"rust/warrant-ir":          true,
			}
			if err != nil || !reflect.DeepEqual(rust, wantRust) {
				t.Errorf("shared Rust Cargo config (rust) selected %v, err %v; want %v", rust, err, wantRust)
			}
		}
		typescript, err := repositoryInputConsumersForChange([]string{input}, packages, "typescript")
		if input != boardVMResponseExchangesPath && input != boardVMTypeScriptInputSupervisorPath && input != boardVMClientRustCargoConfigPath && (err != nil || len(typescript) != 0) {
			t.Errorf("client-only input %s (typescript) selected %v, err %v", input, typescript, err)
		}
		if input == "code/scripts/board_vm_client_reset_metadata.py" || input == "code/scripts/tests/test_board_vm_client_reset_metadata.py" || input == "code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json" {
			for _, language := range []string{"go", "java"} {
				selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
				if err != nil || len(selected) != 0 {
					t.Errorf("metadata input %s (%s) selected %v, err %v; want no other consumer", input, language, selected, err)
				}
			}
		}
		if input == boardVMClientRustCargoConfigPath && (err != nil || len(typescript) != 1 || !typescript["typescript/game-input-frame"]) {
			t.Errorf("shared Rust Cargo config (typescript) selected %v, err %v; want TypeScript game-input-frame", typescript, err)
		}
		python, err := repositoryInputConsumersForChange([]string{input}, packages, "python")
		if input == boardVMClientRustCargoConfigPath && (err != nil || !reflect.DeepEqual(python, map[string]bool{"python/warrant-oracle": true})) {
			t.Errorf("shared Rust Cargo config (python) selected %v, err %v; want only python/warrant-oracle", python, err)
		}
	}
	for _, lookalike := range []string{
		boardVMClientResetControlsPath + ".bak",
		boardVMClientResetControlsTestPath + "c",
		"code/scripts/board_vm_client_reset_metadata.py.bak",
		"code/scripts/tests/test_board_vm_client_reset_metadata.py.bak",
		"code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json.bak",
		"code/scripts/board_vm_client_reset_metadata.py/child.py",
		"code/scripts/tests/fixtures/nested/board-vm-client-reset-metadata-v1.json",
		"code\\scripts\\board_vm_client_reset_metadata.py",
		boardVMClientRustCargoConfigPath + ".bak",
		"code/scripts/sub/board_vm_client_reset_controls.py",
	} {
		if isBoardVMClientResetControlInput(lookalike) {
			t.Errorf("RESET control input predicate accepted lookalike %q", lookalike)
		}
		selected, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", lookalike, selected, err)
		}
	}
	if _, err := repositoryInputConsumersForChange([]string{boardVMClientResetControlsPath}, packages[1:], "all"); err == nil {
		t.Fatal("RESET control change without its Rust client consumer must fail closed")
	}
	for _, input := range []string{
		"code/scripts/board_vm_client_reset_metadata.py",
		"code/scripts/tests/test_board_vm_client_reset_metadata.py",
		"code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json",
	} {
		if _, err := repositoryInputConsumersForChange([]string{input}, packages[1:], "all"); err == nil {
			t.Fatalf("RESET metadata input %s without its Rust client consumer must fail closed", input)
		}
	}
	if got := repositoryInputsForPackage("rust/board-vm-client"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("Rust Board VM client fallback hash inputs = %v; want %v", got, wantInputs)
	}
	exported := repositoryInputsByPackage()["rust/board-vm-client"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Rust Board VM client Kiln inputs = %#v; want eight exact paths", exported)
	}

	root := t.TempDir()
	allHashInputs := append(append([]string(nil), wantInputs...), repositoryInputsForPackage("rust/board-vm-protocol")...)
	for _, input := range allHashInputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	clientRoot := filepath.Join(root, "code/packages/rust/board-vm-client")
	otherRoot := filepath.Join(root, "code/packages/rust/board-vm-protocol")
	for _, dir := range []string{clientRoot, otherRoot} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "marker"), []byte("source\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	client := discovery.Package{Name: "rust/board-vm-client", Language: "rust", Path: clientRoot}
	other := discovery.Package{Name: "rust/board-vm-protocol", Language: "rust", Path: otherRoot}
	for _, input := range wantInputs {
		clientBefore, err := hasher.HashPackageWithRepositoryInputs(client, root, wantInputs)
		if err != nil {
			t.Fatal(err)
		}
		otherBefore, err := hasher.HashPackageWithRepositoryInputs(other, root, repositoryInputsForPackage(other.Name))
		if err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.WriteFile(path, []byte("changed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		clientAfter, err := hasher.HashPackageWithRepositoryInputs(client, root, wantInputs)
		if err != nil {
			t.Fatal(err)
		}
		otherAfter, err := hasher.HashPackageWithRepositoryInputs(other, root, repositoryInputsForPackage(other.Name))
		if err != nil {
			t.Fatal(err)
		}
		if clientBefore == clientAfter {
			t.Errorf("editing declared RESET input %s did not change the Rust client hash", input)
		}
		wantProtocolChange := input == boardVMTypeScriptInputSupervisorPath
		if protocolChanged := otherBefore != otherAfter; protocolChanged != wantProtocolChange {
			t.Errorf("editing RESET input %s changed the protocol hash: %t; want %t", input, protocolChanged, wantProtocolChange)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
}

func TestBoardVMResetMetadataInputsSelectTheRustClient(t *testing.T) {
	packages := []discovery.Package{{Name: "rust/board-vm-client", Language: "rust"}}
	for _, input := range []struct {
		name string
		path string
	}{
		{name: "metadata_helper", path: "code/scripts/board_vm_client_reset_metadata.py"},
		{name: "metadata_test", path: "code/scripts/tests/test_board_vm_client_reset_metadata.py"},
		{name: "metadata_fixture", path: "code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json"},
	} {
		t.Run(input.name, func(t *testing.T) {
			all, err := repositoryInputConsumersForChange([]string{input.path}, packages, "all")
			if err != nil || !reflect.DeepEqual(all, map[string]bool{"rust/board-vm-client": true}) {
				t.Fatalf("metadata path %s must select only the Rust client in all builds: selected=%v err=%v", input.path, all, err)
			}
			rust, err := repositoryInputConsumersForChange([]string{input.path}, packages, "rust")
			if err != nil || !reflect.DeepEqual(rust, map[string]bool{"rust/board-vm-client": true}) {
				t.Fatalf("metadata path %s must select the Rust client in Rust builds: selected=%v err=%v", input.path, rust, err)
			}
		})
	}
}

func TestBoardVMResetMetadataInputsAppearInKilnExport(t *testing.T) {
	want := []string{
		"code/fixtures/board-vm/protocol/v1/response-exchanges.tsv",
		"code/scripts/board_vm_client_reset_controls.py",
		"code/scripts/tests/test_board_vm_client_reset_controls.py",
		"code/scripts/board_vm_client_reset_metadata.py",
		"code/scripts/tests/test_board_vm_client_reset_metadata.py",
		"code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json",
		"code/scripts/warrant_negctl.py",
		"code/packages/rust/.cargo/config.toml",
	}
	exported := repositoryInputsByPackage()["rust/board-vm-client"]
	if exported == nil || !reflect.DeepEqual(exported.paths, want) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Rust client Kiln metadata inputs must match the eight exact paths: got=%#v want=%v", exported, want)
	}
}

func TestBoardVMResetMetadataInputsAppearInFallbackCacheKey(t *testing.T) {
	want := []string{
		"code/fixtures/board-vm/protocol/v1/response-exchanges.tsv",
		"code/scripts/board_vm_client_reset_controls.py",
		"code/scripts/tests/test_board_vm_client_reset_controls.py",
		"code/scripts/board_vm_client_reset_metadata.py",
		"code/scripts/tests/test_board_vm_client_reset_metadata.py",
		"code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json",
		"code/scripts/warrant_negctl.py",
		"code/packages/rust/.cargo/config.toml",
	}
	if got := repositoryInputsForPackage("rust/board-vm-client"); !reflect.DeepEqual(got, want) {
		t.Fatalf("Rust client fallback cache inputs must include the metadata helper, test, and fixture: got=%v want=%v", got, want)
	}
}

func TestBoardVMTypeScriptInputControlChangesOnlyItsConsumerHash(t *testing.T) {
	root := t.TempDir()
	allInputs := append([]string(nil), repositoryInputsForPackage("typescript/board-vm-client")...)
	allInputs = append(allInputs, repositoryInputsForPackage("rust/board-vm-protocol")...)
	allInputs = append(allInputs, boardVMTypeScriptInputSupervisorPath)
	for _, input := range allInputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, consumer := range []struct {
		name, language, marker string
	}{
		{"typescript/board-vm-client", "typescript", "// package\n"},
		{"rust/board-vm-protocol", "rust", "// package\n"},
		{"rust/board-vm-ir", "rust", "// package\n"},
		{"rust/warrant-grammar", "rust", "// package\n"},
	} {
		packageRoot := filepath.Join(root, filepath.FromSlash("code/packages/"+consumer.name))
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "marker"), []byte(consumer.marker), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	typescriptPkg := discovery.Package{
		Name: "typescript/board-vm-client", Language: "typescript",
		Path: filepath.Join(root, filepath.FromSlash("code/packages/typescript/board-vm-client")),
	}
	rustPkg := discovery.Package{
		Name: "rust/board-vm-protocol", Language: "rust",
		Path: filepath.Join(root, filepath.FromSlash("code/packages/rust/board-vm-protocol")),
	}
	warrantPkg := discovery.Package{
		Name: "rust/warrant-grammar", Language: "rust",
		Path: filepath.Join(root, filepath.FromSlash("code/packages/rust/warrant-grammar")),
	}
	irPkg := discovery.Package{
		Name: "rust/board-vm-ir", Language: "rust",
		Path: filepath.Join(root, filepath.FromSlash("code/packages/rust/board-vm-ir")),
	}
	inputs := repositoryInputsForPackage("typescript/board-vm-client")
	beforeTS, err := hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	rustInputs := repositoryInputsForPackage("rust/board-vm-protocol")
	beforeRust, err := hasher.HashPackageWithRepositoryInputs(rustPkg, root, rustInputs)
	if err != nil {
		t.Fatal(err)
	}
	warrantInputs := []string{boardVMTypeScriptInputSupervisorPath}
	beforeWarrant, err := hasher.HashPackageWithRepositoryInputs(warrantPkg, root, warrantInputs)
	if err != nil {
		t.Fatal(err)
	}
	beforeIR, err := hasher.HashPackageWithRepositoryInputs(irPkg, root, []string{boardVMTypeScriptInputSupervisorPath})
	if err != nil {
		t.Fatal(err)
	}
	controlPath := filepath.Join(root, filepath.FromSlash(boardVMTypeScriptInputControlsPath))
	if err := os.WriteFile(controlPath, []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterTS, err := hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	afterRust, err := hasher.HashPackageWithRepositoryInputs(rustPkg, root, rustInputs)
	if err != nil {
		t.Fatal(err)
	}
	afterWarrant, err := hasher.HashPackageWithRepositoryInputs(warrantPkg, root, warrantInputs)
	if err != nil {
		t.Fatal(err)
	}
	afterIR, err := hasher.HashPackageWithRepositoryInputs(irPkg, root, []string{boardVMTypeScriptInputSupervisorPath})
	if err != nil {
		t.Fatal(err)
	}
	if beforeTS == afterTS {
		t.Fatal("editing the TypeScript input-control helper did not change its package hash")
	}
	if beforeRust != afterRust {
		t.Fatal("editing the TypeScript-only input-control helper changed the Rust package hash")
	}
	if beforeWarrant != afterWarrant {
		t.Fatal("editing the unrelated TypeScript helper changed the Warrant package hash")
	}
	if beforeIR != afterIR {
		t.Fatal("editing the TypeScript-only helper changed the IR package hash")
	}
	if err := os.WriteFile(controlPath, []byte("initial\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	supervisorPath := filepath.Join(root, filepath.FromSlash(boardVMTypeScriptInputSupervisorPath))
	if err := os.WriteFile(supervisorPath, []byte("changed supervisor\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterTS, err = hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	afterRust, err = hasher.HashPackageWithRepositoryInputs(rustPkg, root, rustInputs)
	if err != nil {
		t.Fatal(err)
	}
	afterWarrant, err = hasher.HashPackageWithRepositoryInputs(warrantPkg, root, warrantInputs)
	if err != nil {
		t.Fatal(err)
	}
	afterIR, err = hasher.HashPackageWithRepositoryInputs(irPkg, root, []string{boardVMTypeScriptInputSupervisorPath})
	if err != nil {
		t.Fatal(err)
	}
	if beforeTS == afterTS || beforeWarrant == afterWarrant {
		t.Fatal("editing the shared process-tree supervisor did not change both TypeScript and Warrant package hashes")
	}
	if beforeRust == afterRust || beforeIR == afterIR {
		t.Fatal("editing the shared process-tree supervisor did not change protocol and IR hashes")
	}
	baseConfigPath := filepath.Join(root, filepath.FromSlash(boardVMTypeScriptBaseConfigPath))
	beforeBaseConfigTS, err := hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(baseConfigPath, []byte("changed TypeScript base config\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterBaseConfigTS, err := hasher.HashPackageWithRepositoryInputs(typescriptPkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeBaseConfigTS == afterBaseConfigTS {
		t.Fatal("editing the shared TypeScript base config did not change the Board VM client package hash")
	}
}

func TestBoardVMProtocolCorpusInputsChangeBothConsumerHashes(t *testing.T) {
	root := t.TempDir()
	consumers := []struct {
		name, language string
	}{
		{"rust/board-vm-protocol", "rust"},
		{"typescript/board-vm-client", "typescript"},
		{"java/board-vm-protocol", "java"},
	}
	allFiles := make(map[string]bool)
	allTrees := make(map[string]bool)
	for _, consumer := range consumers {
		inputs := repositoryInputsForPackage(consumer.name)
		trees := repositoryInputTreesForPackage(consumer.name)
		for _, tree := range trees {
			allTrees[tree] = true
		}
		for _, file := range repositoryFileInputsExcludingTrees(inputs, trees) {
			allFiles[file] = true
		}
		packageRoot := filepath.Join(root, filepath.FromSlash("code/packages/"+consumer.name))
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "marker"), []byte("package\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for input := range allFiles {
		writeBoardVMHashFixture(t, root, input, []byte("initial\n"))
	}
	for tree := range allTrees {
		writeBoardVMHashFixture(t, root, tree+"/nested/initial.tfv", []byte("tree\n"))
	}

	hash := func(consumer struct{ name, language string }) string {
		t.Helper()
		packageRoot := filepath.Join(root, filepath.FromSlash("code/packages/"+consumer.name))
		pkg := discovery.Package{Name: consumer.name, Language: consumer.language, Path: packageRoot}
		var value string
		var err error
		if consumer.name == "rust/board-vm-protocol" {
			value, err = hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		} else {
			value, err = hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(consumer.name))
		}
		if err != nil {
			t.Fatalf("hash %s: %v", consumer.name, err)
		}
		return value
	}

	for _, input := range []string{boardVMProtocolVectorsPath, boardVMProtocolReferencePath} {
		before := make([]string, len(consumers))
		for i, consumer := range consumers {
			before[i] = hash(consumer)
		}
		writeBoardVMHashFixture(t, root, input, []byte("changed\n"))
		for i, consumer := range consumers {
			if after := hash(consumer); before[i] == after {
				t.Errorf("editing shared input %s did not change %s package hash", input, consumer.name)
			}
		}
		writeBoardVMHashFixture(t, root, input, []byte("initial\n"))
		for i, consumer := range consumers {
			if restored := hash(consumer); before[i] != restored {
				t.Errorf("restoring shared input %s did not restore %s package hash", input, consumer.name)
			}
		}
	}
}

func TestCSharpSharedBVMInputsChangeAllConsumerHashesAndRestore(t *testing.T) {
	root := t.TempDir()
	consumers := []struct {
		name, language string
	}{
		{"csharp/board-vm-protocol", "csharp"},
		{"java/board-vm-protocol", "java"},
		{"rust/board-vm-protocol", "rust"},
		{"typescript/board-vm-client", "typescript"},
	}
	allFiles := make(map[string]bool)
	allTrees := make(map[string]bool)
	for _, consumer := range consumers {
		inputs := repositoryInputsForPackage(consumer.name)
		trees := repositoryInputTreesForPackage(consumer.name)
		for _, tree := range trees {
			allTrees[tree] = true
		}
		for _, input := range repositoryFileInputsExcludingTrees(inputs, trees) {
			allFiles[input] = true
		}
		packageRoot := filepath.Join(root, filepath.FromSlash("code/packages/"+consumer.name))
		if err := os.MkdirAll(packageRoot, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(packageRoot, "marker"), []byte("package\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for input := range allFiles {
		writeBoardVMHashFixture(t, root, input, []byte("initial\n"))
	}
	for tree := range allTrees {
		writeBoardVMHashFixture(t, root, tree+"/nested/initial.tfv", []byte("tree\n"))
	}
	writeCSharpFixtureFile(t, root, "code/packages/csharp/board-vm-protocol/global.json", []byte("{\"sdk\":{\"version\":\"10.0.404\"}}\n"))
	writeCSharpFixtureFile(t, root, "code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj", []byte("<Project />\n"))
	writeCSharpFixtureFile(t, root, "code/packages/csharp/test-bootstrap/L0/Runner.cs", []byte("class Runner {}\n"))
	hash := func(consumer struct{ name, language string }) string {
		t.Helper()
		packageRoot := filepath.Join(root, filepath.FromSlash("code/packages/"+consumer.name))
		pkg := discovery.Package{Name: consumer.name, Language: consumer.language, Path: packageRoot}
		var value string
		var err error
		if consumer.name == "csharp/board-vm-protocol" || consumer.name == "rust/board-vm-protocol" {
			value, err = hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		} else {
			value, err = hasher.HashPackageWithRepositoryInputs(pkg, root, repositoryInputsForPackage(consumer.name))
		}
		if err != nil {
			t.Fatalf("hash %s: %v", consumer.name, err)
		}
		return value
	}
	for _, input := range []string{boardVMProtocolVectorsPath, boardVMProtocolReferencePath} {
		before := make([]string, len(consumers))
		for i, consumer := range consumers {
			before[i] = hash(consumer)
		}
		writeBoardVMHashFixture(t, root, input, []byte("changed\n"))
		for i, consumer := range consumers {
			if after := hash(consumer); before[i] == after {
				t.Errorf("editing shared input %s did not change %s package hash", input, consumer.name)
			}
		}
		writeBoardVMHashFixture(t, root, input, []byte("initial\n"))
		for i, consumer := range consumers {
			if restored := hash(consumer); before[i] != restored {
				t.Errorf("restoring shared input %s did not restore %s package hash", input, consumer.name)
			}
		}
	}
}

func TestBoardVMResponseExchangeFixtureChangesBothClientHashesOnly(t *testing.T) {
	root := t.TempDir()
	consumers := []discovery.Package{
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "java/board-vm-protocol", Language: "java"},
	}
	inputSeen := map[string]bool{}
	treeSeen := map[string]bool{}
	var allFiles, allTrees []string
	for i := range consumers {
		pkg := &consumers[i]
		pkg.Path = filepath.Join(root, filepath.FromSlash("code/packages/"+pkg.Name))
		writeBoardVMHashFixture(t, root, "code/packages/"+pkg.Name+"/marker", []byte("// package\n"))
		for _, input := range repositoryFileInputsExcludingTrees(repositoryInputsForPackage(pkg.Name), repositoryInputTreesForPackage(pkg.Name)) {
			if !inputSeen[input] {
				inputSeen[input] = true
				allFiles = append(allFiles, input)
			}
		}
		for _, tree := range repositoryInputTreesForPackage(pkg.Name) {
			if !treeSeen[tree] {
				treeSeen[tree] = true
				allTrees = append(allTrees, tree)
			}
		}
	}
	for _, input := range allFiles {
		writeBoardVMHashFixture(t, root, input, []byte("initial\n"))
	}
	for _, tree := range allTrees {
		writeBoardVMHashFixture(t, root, tree+"/nested/initial.tfv", []byte("tree input\n"))
	}
	hash := func(pkg discovery.Package) string {
		t.Helper()
		got, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		return got
	}
	before := make(map[string]string, len(consumers))
	for _, pkg := range consumers {
		before[pkg.Name] = hash(pkg)
	}
	writeBoardVMHashFixture(t, root, boardVMResponseExchangesPath, []byte("changed response exchange row\n"))
	for _, pkg := range consumers {
		after := hash(pkg)
		if pkg.Name == "rust/board-vm-client" || pkg.Name == "typescript/board-vm-client" {
			if before[pkg.Name] == after {
				t.Errorf("editing %s did not change %s package hash", boardVMResponseExchangesPath, pkg.Name)
			}
		} else if before[pkg.Name] != after {
			t.Errorf("editing %s unexpectedly changed nonconsumer %s package hash", boardVMResponseExchangesPath, pkg.Name)
		}
	}
}

func TestBoardVMJavaAndResetRepositoryInputRoutesCoexist(t *testing.T) {
	packages := []discovery.Package{
		{Name: "java/board-vm-protocol", Language: "java"},
		{Name: "rust/board-vm-client", Language: "rust"},
		{Name: "rust/board-vm-bluetooth", Language: "rust"},
		{Name: "rust/fixed-point", Language: "rust"},
		{Name: "rust/game-clock", Language: "rust"},
		{Name: "rust/ca-assurance-report", Language: "rust"},
		{Name: "rust/warrant-ir", Language: "rust"},
		{Name: "python/warrant-oracle", Language: "python"},
		{Name: "typescript/game-input-frame", Language: "typescript"},
	}
	changed := []string{javaBoardVMProtocolInputPaths[0], boardVMClientRustCargoConfigPath}
	wantByLanguage := map[string]map[string]bool{
		"all": {
			"java/board-vm-protocol":      true,
			"rust/board-vm-client":        true,
			"rust/board-vm-bluetooth":     true,
			"rust/fixed-point":            true,
			"rust/game-clock":             true,
			"rust/ca-assurance-report":    true,
			"rust/warrant-ir":             true,
			"python/warrant-oracle":       true,
			"typescript/game-input-frame": true,
		},
		"java": {"java/board-vm-protocol": true},
		"rust": {
			"rust/board-vm-client":     true,
			"rust/board-vm-bluetooth":  true,
			"rust/fixed-point":         true,
			"rust/game-clock":          true,
			"rust/ca-assurance-report": true,
			"rust/warrant-ir":          true,
		},
		"python":     {"python/warrant-oracle": true},
		"typescript": {"typescript/game-input-frame": true},
		"go":         {},
	}
	for language, want := range wantByLanguage {
		got, err := repositoryInputConsumersForChange(changed, packages, language)
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("Java+RESET changes (%s) selected %v, err %v; want %v", language, got, err, want)
		}
	}
	if got, want := repositoryInputsForPackage("java/board-vm-protocol"), javaBoardVMProtocolInputPaths; !reflect.DeepEqual(got, want) {
		t.Errorf("Java package inputs = %v; want %v", got, want)
	}
	if got, want := repositoryInputsForPackage("python/warrant-oracle"), []string{warrantOracleCargoConfig}; !reflect.DeepEqual(got, want) {
		t.Errorf("Warrant oracle fallback inputs = %v; want %v", got, want)
	}
}
