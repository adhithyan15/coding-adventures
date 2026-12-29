package main

import (
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

func TestBoardVMIRBuildFrontsRunOnlyIROwnedCRCIndependentChecks(t *testing.T) {
	root := filepath.Clean(filepath.Join("..", "..", "..", ".."))
	required := []string{
		"python ../../../scripts/run_board_vm_ir_evidence.py",
		"python ../../../scripts/test_run_board_vm_ir_evidence.py",
		"python ../../../scripts/test_board_vm_ir_mutant.py",
		"python ../../../scripts/check_board_vm_ir_mutant.py --check",
		"python ../../../scripts/tests/test_warrant_negctl.py",
	}
	for _, name := range []string{"BUILD", "BUILD_windows"} {
		path := filepath.Join(root, "code", "packages", "rust", "board-vm-ir", name)
		commands := discovery.ReadLines(path)
		for _, requiredCommand := range required {
			count := 0
			for _, command := range commands {
				if command == requiredCommand {
					count++
				}
			}
			if count != 1 {
				t.Errorf("%s command %q occurs %d times; want exactly once", name, requiredCommand, count)
			}
		}
		for _, forbiddenPath := range []string{
			"test_run_board_vm_crc_evidence.py",
			"test_board_vm_crc_mutant.py",
		} {
			for _, command := range commands {
				if strings.Contains(command, forbiddenPath) {
					t.Errorf("%s runs CRC-only protocol command %q", name, command)
				}
			}
		}
	}
}

func TestBoardVMIREvidenceInputRoutesExactly(t *testing.T) {
	want := []string{
		"code/packages/rust/Cargo.lock",
		"code/specs/BVM22-static-capability-tables.md",
		"code/specs/board-vm-ir.warrant", "code/packages/rust/board-vm-ir/evidence.bindings",
		"code/specs/fixtures/board-vm-ir-v1/call-u8.tfv", "code/specs/fixtures/board-vm-ir-v1/call-u16.tfv",
		"code/specs/fixtures/board-vm-ir-v1/generate.py", "code/specs/fixtures/board-vm-ir-v1/test_generate.py", "code/specs/fixtures/board-vm-ir-v1/README.md",
		"code/packages/rust/board-vm-ir/tests/generated/warrant_evidence.rs", "code/packages/rust/board-vm-ir/tests/generated/tables/call_u8.tfv", "code/packages/rust/board-vm-ir/tests/generated/tables/call_u16.tfv",
		"code/packages/rust/board-vm-ir/tests/warrant_evidence.rs", "code/packages/rust/board-vm-ir/evidence/test-manifest.json",
		"code/packages/rust/board-vm-ir/Cargo.toml", "code/packages/rust/board-vm-ir/BUILD", "code/packages/rust/board-vm-ir/BUILD_windows",
		"code/scripts/run_board_vm_ir_evidence.py", "code/scripts/test_run_board_vm_ir_evidence.py", "code/scripts/run_board_vm_crc_evidence.py",
		"code/scripts/check_board_vm_ir_mutant.py", "code/scripts/test_board_vm_ir_mutant.py", "code/scripts/check_board_vm_crc_mutant.py", "code/scripts/warrant_negctl.py", "code/scripts/tests/test_warrant_negctl.py",
		"code/packages/rust/warrant-grammar/Cargo.toml", "code/packages/rust/warrant-grammar/src",
		"code/packages/rust/ct-compare/Cargo.toml", "code/packages/rust/ct-compare/src",
		"code/packages/rust/sha256/Cargo.toml", "code/packages/rust/sha256/src",
		"code/packages/rust/test-bootstrap/Cargo.toml", "code/packages/rust/test-bootstrap/src",
		"code/packages/rust/zeroize/Cargo.toml", "code/packages/rust/zeroize/src",
		"code/packages/rust/directed-graph/Cargo.toml", "code/packages/rust/directed-graph/src",
		"code/packages/rust/grammar-tools/Cargo.toml", "code/packages/rust/grammar-tools/src",
		"code/packages/rust/graph/Cargo.toml", "code/packages/rust/graph/src",
		"code/packages/rust/lexer/Cargo.toml", "code/packages/rust/lexer/src",
		"code/packages/rust/parser/Cargo.toml", "code/packages/rust/parser/src",
		"code/packages/rust/state-machine/Cargo.toml", "code/packages/rust/state-machine/src",
		"code/grammars/warrant",
	}
	if !reflect.DeepEqual(boardVMIREvidencePaths, want) {
		t.Fatalf("IR matcher inputs differ: %#v", boardVMIREvidencePaths)
	}
	if got := repositoryInputsForPackage("rust/board-vm-ir"); !reflect.DeepEqual(got, want) {
		t.Fatalf("hash inputs = %#v", got)
	}
	exported := repositoryInputsByPackage()["rust/board-vm-ir"]
	if exported == nil || !reflect.DeepEqual(exported.paths, want) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("export = %#v", exported)
	}
	var declaredTrees []string
	for _, consumer := range repositoryInputConsumers {
		if consumer.name == "rust/board-vm-ir" {
			declaredTrees = consumer.treePaths
		}
	}
	if !reflect.DeepEqual(declaredTrees, boardVMIREvidenceTreePaths) {
		t.Fatalf("grammar tree inputs = %v", declaredTrees)
	}

	root := filepath.Clean(filepath.Join("..", "..", "..", ".."))
	packages, err := discovery.DiscoverPackagesAllPlatforms(filepath.Join(root, "code"))
	if err != nil {
		t.Fatal(err)
	}
	for _, input := range want {
		if !isBoardVMIREvidenceInput(input) {
			t.Errorf("exact path not matched: %s", input)
		}
	}
	for _, crcOnly := range []string{"code/scripts/test_run_board_vm_crc_evidence.py", "code/scripts/test_board_vm_crc_mutant.py"} {
		if isBoardVMIREvidenceInput(crcOnly) {
			t.Errorf("CRC-only test module must not be an IR direct input: %s", crcOnly)
		}
	}
	if !isBoardVMIREvidenceInput("code/grammars/warrant/warrant.grammar") {
		t.Fatal("embedded Warrant grammar edits must select the IR adopter")
	}
	for _, input := range []string{"code/specs/board-vm-ir.warrant", "code/packages/rust/board-vm-ir/evidence.bindings", "code/specs/fixtures/board-vm-ir-v1/call-u8.tfv", "code/packages/rust/board-vm-ir/BUILD", "code/specs/BVM22-static-capability-tables.md"} {
		selected, err := repositoryInputConsumersForChange([]string{input}, packages, "all")
		if err != nil || !selected["rust/board-vm-ir"] {
			t.Errorf("%s selected %v, err %v", input, selected, err)
		}
		if input == "code/specs/board-vm-ir.warrant" && !selected["rust/warrant-grammar"] {
			t.Errorf("shared Warrant input lost warrant-grammar route")
		}
		if input == "code/packages/rust/board-vm-ir/evidence.bindings" && !selected["rust/warrant-grammar"] {
			t.Errorf("binding must also select the shared table-aware compatibility sweep")
		}
		if input == "code/specs/fixtures/board-vm-ir-v1/call-u8.tfv" ||
			input == "code/specs/fixtures/board-vm-ir-v1/call-u16.tfv" ||
			input == "code/packages/rust/board-vm-ir/tests/generated/tables/call_u8.tfv" ||
			input == "code/packages/rust/board-vm-ir/tests/generated/tables/call_u16.tfv" {
			if !selected["rust/warrant-grammar"] {
				t.Errorf("table input %s must select the shared compatibility sweep", input)
			}
		}
		if input == "code/packages/rust/board-vm-ir/evidence.bindings" && !selected["go/programs/build-tool"] {
			t.Errorf("binding change did not select build-tool")
		}
	}

	for _, bad := range []string{
		"code/specs/board-vm-ir.warrant.bak", "code/specs/fixtures/board-vm-ir-v1/nested/call-u8.tfv", `code\specs\board-vm-ir.warrant`, "code/scripts/check_board_vm_ir_mutant.py.bak",
		// Lookalikes of the BVM22 specification input.
		"code/specs/BVM22-static-capability-tables.md.bak",
		"code/specs/archive/BVM22-static-capability-tables.md",
		"code/specs/BVM27-live-control.md",
		"code/specs/bvm22-static-capability-tables.md",
	} {
		if isBoardVMIREvidenceInput(bad) {
			t.Errorf("accepted lookalike %q", bad)
		}
		selected, err := repositoryInputConsumersForChange([]string{bad}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v", bad, selected, err)
		}
	}
}

func TestBoardVMIRGeneratorEdgeCoversEmbeddedGrammarAndDependencyHashes(t *testing.T) {
	root := filepath.Clean(filepath.Join("..", "..", "..", ".."))
	packages, err := discovery.DiscoverPackagesAllPlatforms(filepath.Join(root, "code"))
	if err != nil {
		t.Fatal(err)
	}
	graph, err := resolver.ResolveDependencies(packages)
	if err != nil {
		t.Fatal(err)
	}
	if !graph.HasEdge("rust/warrant-grammar", "rust/board-vm-ir") {
		t.Fatal("Warrant generator must be an actual build prerequisite of board-vm-ir")
	}
	if !containsString(boardVMIREvidenceTreePaths, "code/grammars/warrant") {
		t.Fatal("the IR evidence package hash must retain the embedded Warrant grammar tree input")
	}
	irPkg, generatorPkg := discovery.Package{}, discovery.Package{}
	for _, pkg := range packages {
		switch pkg.Name {
		case "rust/board-vm-ir":
			irPkg = pkg
		case "rust/warrant-grammar":
			generatorPkg = pkg
		}
	}
	if irPkg.Name == "" || generatorPkg.Name == "" {
		t.Fatal("IR or generator package missing from full discovery")
	}
	closure, err := cacheHashPackages([]discovery.Package{irPkg}, packages, graph, nil)
	if err != nil {
		t.Fatal(err)
	}
	hashes := make(map[string]string, len(closure))
	for _, pkg := range closure {
		hash, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatalf("hash dependency %s: %v", pkg.Name, err)
		}
		hashes[pkg.Name] = hash
	}
	before, err := hasher.HashDeps("rust/board-vm-ir", graph, hashes)
	if err != nil {
		t.Fatal(err)
	}
	originalGeneratorHash := hashes["rust/warrant-grammar"]
	if originalGeneratorHash == "" {
		t.Fatal("generator package hash missing from IR cache closure")
	}
	hashes["rust/warrant-grammar"] = originalGeneratorHash + "-changed-source"
	after, err := hasher.HashDeps("rust/board-vm-ir", graph, hashes)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("changing the actual generator dependency hash must change the IR dependency hash")
	}
}
