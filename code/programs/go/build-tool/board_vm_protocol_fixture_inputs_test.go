package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func expectedBoardVMProtocolRepositoryInputs() []string {
	return []string{
		"code/fixtures/board-vm/protocol/v1/frames.tsv",
		"code/fixtures/board-vm/protocol/v1/reference.py",
		"code/specs/board-vm-protocol.warrant",
		"code/packages/rust/board-vm-protocol/evidence.bindings",
		"code/specs/fixtures/board-vm-crc16-v1/crc16-singletons.tfv",
		"code/specs/fixtures/board-vm-crc16-v1/generate.py",
		"code/specs/fixtures/board-vm-crc16-v1/test_generate.py",
		"code/specs/fixtures/board-vm-crc16-v1/README.md",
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
		"code/specs/fixtures/board-vm-crc16-v1/nested/crc16-singletons.tfv",
		"code/specs/fixtures/board-vm-crc16-v1/crc16-singletons.tfv.bak",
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

func TestBoardVMProtocolCorpusSelectsOnlyTheRustConsumer(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "rust/board-vm-ir", Language: "rust"},
		{Name: "rust/warrant-grammar", Language: "rust"},
		{Name: "go/build-tool", Language: "go"},
		{Name: "go/programs/build-tool", Language: "go"},
	}
	protocolOnly := map[string]bool{"rust/board-vm-protocol": true}
	for _, input := range expectedBoardVMProtocolRepositoryInputs() {
		want := protocolOnly
		if input == "code/specs/board-vm-protocol.warrant" {
			want = map[string]bool{"rust/board-vm-protocol": true, "rust/warrant-grammar": true}
		}
		if input == "code/scripts/warrant_negctl.py" || input == "code/scripts/tests/test_warrant_negctl.py" {
			// The checker is a shared input to the protocol and IR adopters as
			// well as the Warrant grammar package.
			want = map[string]bool{"rust/board-vm-protocol": true, "rust/board-vm-ir": true, "rust/warrant-grammar": true}
		}
		if input == "code/scripts/run_board_vm_crc_evidence.py" ||
			input == "code/scripts/test_run_board_vm_crc_evidence.py" ||
			input == "code/scripts/check_board_vm_crc_mutant.py" ||
			input == "code/scripts/test_board_vm_crc_mutant.py" {
			want = map[string]bool{"rust/board-vm-protocol": true, "rust/board-vm-ir": true}
		}
		if input == "code/packages/rust/board-vm-protocol/evidence.bindings" {
			want = map[string]bool{"rust/board-vm-protocol": true, "go/programs/build-tool": true}
		}
		for _, language := range []string{"all", "rust"} {
			languageWant := want
			if language == "rust" && input == "code/packages/rust/board-vm-protocol/evidence.bindings" {
				languageWant = protocolOnly
			}
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			if err != nil || !reflect.DeepEqual(selected, languageWant) {
				t.Errorf("%s (%s) selected %v, err %v; want %v", input, language, selected, err, languageWant)
			}
		}
		for _, language := range []string{"go", "python", "typescript"} {
			selected, err := repositoryInputConsumersForChange([]string{input}, packages, language)
			languageWant := map[string]bool{}
			if input == "code/packages/rust/board-vm-protocol/evidence.bindings" && language == "go" {
				languageWant = map[string]bool{"go/programs/build-tool": true}
			}
			if err != nil || !reflect.DeepEqual(selected, languageWant) {
				t.Errorf("%s (%s) selected %v, err %v; want %v", input, language, selected, err, languageWant)
			}
		}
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
	exported := repositoryInputsByPackage()["rust/board-vm-protocol"]
	if exported == nil || !reflect.DeepEqual(exported.paths, wantInputs) || len(exported.globs) != 0 || exported.unknown {
		t.Fatalf("Kiln input export = %#v; want exact fixture, evidence, and helper paths", exported)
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
	for _, input := range inputs {
		path := filepath.Join(root, filepath.FromSlash(input))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("initial\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	pkg := discovery.Package{Name: "rust/board-vm-protocol", Language: "rust", Path: packageRoot}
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
			t.Errorf("editing declared source input %s did not change the Rust package hash", input)
		}
	}

	for _, lookalike := range boardVMProtocolLookalikeInputs() {
		path := filepath.Join(root, filepath.FromSlash(lookalike))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("lookalike before\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("lookalike after\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
		if err != nil {
			t.Fatal(err)
		}
		if before != after {
			t.Errorf("lookalike input %s changed the Rust package hash", lookalike)
		}
	}
}
