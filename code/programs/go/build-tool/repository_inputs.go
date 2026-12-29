package main

// Repository-wide input consumers
// ===============================
//
// Change detection normally works in two steps:
//
//	changed file ──(path prefix)──▶ changed package ──(graph)──▶ dependents
//
// That model has a blind spot for a *repository-wide guard*: a test that does
// not read its own package directory but walks the whole tree. The example
// that motivated this file is rust/mosaic-package-resolver. Its tests
//
//   - every_repository_requirement_is_satisfied — parses every
//     mosaic-package.toml under code/ and checks each [dependencies]
//     requirement against the version of the package a build would find;
//   - the layout-binding guard — compiles every .mll under code/ and checks
//     that every slot a component requires is bound;
//
// so a pull request that only bumps mosaic-pkg-toolkit's version, or only
// edits an app's .mll, changes the guard's input without touching a single
// file inside code/packages/rust/mosaic-package-resolver. Prefix matching maps
// that change to the Mosaic package, never to the guard, and CI reported green
// on exactly the drift the guard exists to catch.
//
// # Why not an ordinary graph edge?
//
// The obvious fix — seed the guard crate as a *changed* package, the way
// main.go already seeds go/compiler-ir for its external fixture — is wrong in
// a costly way here. A changed package drags in all of its transitive
// dependents, and mosaic-package-resolver is a library: the artifact builder,
// every Mosaic emitter, mosaic-compile, mosaic-dev and VisiCalc all link it.
// Measured on the real repository that is 72 packages for a one-line .mll
// edit, and none of those dependents' code changed — only the data the guard
// reads did.
//
// So a repository input consumer is selected the way a *test* is selected,
// not the way a *library* is:
//
//	affected = AffectedNodes(changed packages)      — the normal closure
//	         ∪ input consumers whose paths changed  — no dependents
//	         + prerequisites of all of the above    — so it can build
//
// The prerequisites are still added (expandAffectedSetWithPrereqs), because a
// fresh CI runner has to be able to build the consumer.
//
// # Rules every entry follows (shared with the fixture seeds in main.go)
//
//   - Paths are raw Git paths, slash-separated and repository-relative. They
//     are not cleaned: a backslash or nested lookalike must not broaden
//     selection.
//   - Nothing is stat'ed, so a deleted or renamed-away source still selects
//     the consumer — a deletion is a change to what the guard walks.
//   - A single-language invocation (-language X) only selects consumers of
//     language X, exactly like every other seed.
//   - A matching change whose consumer has gone missing from discovery is a
//     hard error, not a silent skip: a guard that quietly stops being
//     scheduled is indistinguishable from a guard that passes.
//
// Adding a consumer is one table row. Keep `matches` narrow and literal; a
// predicate that matches too much costs CI time, one that matches too little
// recreates the blind spot this file exists to close.

import (
	"fmt"
	"path"
	"slices"
	"sort"
	"strings"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// repositoryInputConsumer names one package whose tests read files outside
// its own directory, and the predicate over changed paths that selects it.
type repositoryInputConsumer struct {
	name     string // qualified package name, e.g. "rust/mosaic-package-resolver"
	language string // its discovery language, for -language filtering
	inputs   string // human description, printed when the consumer is selected
	matches  func(changed string) bool
	// paths declares the same inputs as `matches`, as repo-relative paths
	// (a file, or a directory meaning "everything beneath it"). The
	// -emit-kiln-graph export publishes these so Kiln can key the consumer on
	// their content. A predicate that cannot be written as a finite path list
	// (the Mosaic walk: any .mll/.mil/.msl/mosaic-package.toml under code/)
	// leaves this nil; the export then lists no paths for it. A test pins
	// every declared path to its predicate so the two cannot drift.
	paths []string
	// treePaths marks the subset of paths whose cache input kind is explicitly
	// recursive tree. A file/directory substitution is rejected by the hasher.
	treePaths []string
	// globs declares inputs that are a pattern rather than a finite list
	// (`**` any depth including none, `*` within one segment), for
	// predicates such as the Mosaic walk. A test pins them to the predicate
	// over a fixture tree. A row must declare paths, globs, or both; the
	// export marks one that declares neither repo_inputs_unknown so a future
	// predicate-only row cannot silently export an empty list.
	globs []string
}

// D21e/D21l tests consume the exact shared catalog and actual registry source.
// Return fresh slices so cache/export callers cannot rewrite shared state.
const snapshotCatalogSchemaPath = "code/specs/schemas/capability_operations.schema.json"
const snapshotCatalogDataPath = "code/specs/schemas/capability_operations.v1.json"

func snapshotCatalogRepositoryInputs() []string {
	return []string{
		"code/packages/typescript/capability-registry/package-lock.json",
		"code/packages/typescript/capability-registry/package.json",
		"code/packages/typescript/capability-registry/required_capabilities.json",
		"code/packages/typescript/capability-registry/src/bytes.ts",
		"code/packages/typescript/capability-registry/src/errors.ts",
		"code/packages/typescript/capability-registry/src/host.ts",
		"code/packages/typescript/capability-registry/src/index.ts",
		"code/packages/typescript/capability-registry/src/internal.ts",
		"code/packages/typescript/capability-registry/tsconfig.json",
		snapshotCatalogSchemaPath,
		snapshotCatalogDataPath,
	}
}

func isSnapshotCatalogInput(changed string) bool {
	for _, path := range snapshotCatalogRepositoryInputs() {
		if changed == path {
			return true
		}
	}
	return false
}

// mosaicRepositoryGlobs is exactly isMosaicRepositorySource as globs.
var mosaicRepositoryGlobs = []string{
	"code/**/?*.mil",
	"code/**/?*.mll",
	"code/**/?*.msl",
	"code/**/mosaic-package.toml",
}

// Declared input path sets, one per predicate in this file. They mirror the
// predicates exactly (see TestRepositoryInputPathsAgreeWithPredicates).
const caAssuranceCompileInputPath = "code/specs/data/weakness-registry-v1.json"

var (
	nativePerlBuildPaths = []string{
		"code/scripts/check-perl-extension-windows.ps1",
		"code/packages/rust/perl-bridge/Cargo.toml",
		"code/packages/rust/perl-bridge/build.rs",
		"code/packages/rust/perl-bridge/src",
	}
	// ingot8IsaTableInputPaths are the two files rust/ingot8-isa-table-check
	// embeds with include_str!: the isa-table data and the contract whose digest
	// paragraph a unit test pins.
	ingot8IsaTableInputPaths = []string{
		"code/specs/data/ingot8/isa-table.tsv",
		"code/specs/ISA-ingot8-step-model.md",
	}
	ctCompareInputPaths = []string{
		"code/specs/fixtures/ct-compare-v1",
		"code/scripts/ct_compare_tfv.py",
		"code/scripts/ct_compare_conformance.py",
		"code/scripts/tfv.py",
	}
	ctCompareCorpusPaths              = []string{"code/specs/fixtures/ct-compare-v1/cases.json"}
	boardVMProtocolVectorsPath        = "code/fixtures/board-vm/protocol/v1/frames.tsv"
	boardVMProtocolReferencePath      = "code/fixtures/board-vm/protocol/v1/reference.py"
	boardVMCSharpBVM13Path            = "code/specs/BVM13-csharp-board-vm-protocol-foundation.md"
	boardVMCSharpBVM01Path            = "code/specs/BVM01-board-vm-protocol.md"
	boardVMCSharpBVM09Path            = "code/specs/BVM09-board-vm-protocol-conformance-corpus.md"
	boardVMCSharpTestBootstrapProject = "code/packages/csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj"
	boardVMCSharpSdkSelectorPath      = "code/scripts/board_vm_csharp_sdk_selector.py"
	boardVMCSharpSdkSelectorTestsPath = "code/scripts/tests/test_board_vm_csharp_sdk_selector.py"
	boardVMCSharpWorkflowPath         = ".github/workflows/ci.yml"
	boardVMCSharpSourceGlobs          = []string{
		"code/packages/csharp/test-bootstrap/**/*.cs",
		"code/packages/csharp/test-bootstrap/**/*.cS",
		"code/packages/csharp/test-bootstrap/**/*.Cs",
		"code/packages/csharp/test-bootstrap/**/*.CS",
	}
	boardVMBluetoothWriteControlPaths = []string{
		".cargo/config.toml",
		"code/packages/rust/.cargo/config.toml",
		"code/packages/rust/Cargo.lock",
		"code/packages/rust/Cargo.toml",
		"code/packages/rust/board-vm-bluetooth/BUILD",
		"code/scripts/board_vm_bluetooth_write_controls.py",
		"code/scripts/tests/test_board_vm_bluetooth_write_controls.py",
		"code/scripts/warrant_negctl.py",
	}
	// These refusal-only leaf paths are appended to the exported selector path
	// list, but stay out of the rootless required hash list above. Kiln v1
	// handles them as an absent empty-tree, present file, or directory tree.
	boardVMBluetoothOptionalRefusalPaths = []string{
		".cargo/config",
		"code/packages/rust/.cargo/config",
		"rust-toolchain",
		"rust-toolchain.toml",
	}
	boardVMBluetoothWriteControlRoutePaths = append(
		append([]string(nil), boardVMBluetoothWriteControlPaths...),
		boardVMBluetoothOptionalRefusalPaths...,
	)
	javaBoardVMProtocolInputPaths = []string{
		"code/specs/BVM12-java-board-vm-protocol-foundation.md",
		"code/specs/BVM01-board-vm-protocol.md",
		"code/specs/BVM09-board-vm-protocol-conformance-corpus.md",
		boardVMProtocolVectorsPath,
		boardVMProtocolReferencePath,
	}
	boardVMResponseExchangesPath          = "code/fixtures/board-vm/protocol/v1/response-exchanges.tsv"
	boardVMPingSessionFixturePath         = "code/fixtures/board-vm/protocol/v1/ping-session.tsv"
	boardVMTypeScriptBaseConfigPath       = "code/packages/typescript/tsconfig.base.json"
	boardVMTypeScriptInputControlsPath    = "code/scripts/board_vm_typescript_input_controls.py"
	boardVMTypeScriptInputSupervisorPath  = "code/scripts/warrant_negctl.py"
	boardVMClientResetControlsPath        = "code/scripts/board_vm_client_reset_controls.py"
	boardVMClientResetControlsTestPath    = "code/scripts/tests/test_board_vm_client_reset_controls.py"
	boardVMClientResetMetadataHelperPath  = "code/scripts/board_vm_client_reset_metadata.py"
	boardVMClientResetMetadataFixturePath = "code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json"
	boardVMClientResetMetadataTestPath    = "code/scripts/tests/test_board_vm_client_reset_metadata.py"
	boardVMClientRustCargoConfigPath      = "code/packages/rust/.cargo/config.toml"
	historicalUnixFixturePath             = "code/specs/fixtures/historical-unix-v1/file-read.json"
	historicalUnixReplayPath              = "code/specs/fixtures/historical-unix-v1/replay_cli.py"
	historicalUnixElixirBuildPath         = "code/specs/fixtures/historical-unix-v1/build_elixir.py"
	historicalUnixBuildNativePath         = "code/specs/fixtures/historical-unix-v1/build_native.py"
	historicalUnixCAdapterPath            = "code/specs/fixtures/historical-unix-v1/test-adapters/c/fixture_cli.c"
	historicalUnixCppAdapterPath          = "code/specs/fixtures/historical-unix-v1/test-adapters/cpp/fixture_cli.cpp"
	historicalUnixJavaAdapterPath         = "code/specs/fixtures/historical-unix-v1/test-adapters/java/FixtureCli.java"
	historicalUnixLuaAdapterPath          = "code/specs/fixtures/historical-unix-v1/test-adapters/lua/fixture_cli.lua"
	historicalUnixCsharpAdapterPath       = "code/specs/fixtures/historical-unix-v1/test-adapters/csharp/FixtureCli.cs"
	historicalUnixCsharpProjectPath       = "code/specs/fixtures/historical-unix-v1/test-adapters/csharp/FixtureCli.csproj"
	historicalUnixFsharpAdapterPath       = "code/specs/fixtures/historical-unix-v1/test-adapters/fsharp/FixtureCli.fs"
	historicalUnixFsharpProjectPath       = "code/specs/fixtures/historical-unix-v1/test-adapters/fsharp/FixtureCli.fsproj"
	historicalUnixBuildDotnetPath         = "code/specs/fixtures/historical-unix-v1/build_dotnet.py"
	historicalUnixDartAdapterPath         = "code/specs/fixtures/historical-unix-v1/test-adapters/dart/fixture_cli.dart"
	historicalUnixKotlinAdapterPath       = "code/specs/fixtures/historical-unix-v1/test-adapters/kotlin/FixtureReplayTest.kt"
	historicalUnixElixirAdapterPath       = "code/specs/fixtures/historical-unix-v1/test-adapters/elixir/fixture_cli.exs"
	historicalUnixHaskellCabalPath        = "code/specs/fixtures/historical-unix-v1/test-adapters/haskell/historical-unix-fixture-cli.cabal"
	historicalUnixHaskellMainPath         = "code/specs/fixtures/historical-unix-v1/test-adapters/haskell/Main.hs"
	historicalUnixBuildOcamlSwiftPath     = "code/specs/fixtures/historical-unix-v1/build_ocaml_swift.py"
	historicalUnixOcamlAdapterPath        = "code/specs/fixtures/historical-unix-v1/test-adapters/ocaml/fixture_cli.ml"
	historicalUnixSwiftPackagePath        = "code/specs/fixtures/historical-unix-v1/test-adapters/swift/Package.swift"
	historicalUnixSwiftMainPath           = "code/specs/fixtures/historical-unix-v1/test-adapters/swift/Sources/FixtureCLI/main.swift"
	historicalUnixWasmAdapterPath         = "code/specs/fixtures/historical-unix-v1/test-adapters/wasm/fixture_cli.mjs"
	historicalUnixWasmComponentPath       = "code/specs/fixtures/historical-unix-v1/test-adapters/wasm/component.test.mjs"
	historicalUnixWasmCompilerRoot        = "code/specs/fixtures/historical-unix-v1/test-adapters/wasm"
	historicalUnixWasmCompilerFiles       = []string{
		historicalUnixWasmCompilerRoot + "/Cargo.toml",
		historicalUnixWasmCompilerRoot + "/Cargo.lock",
		"code/packages/rust/wasm-wast-parser/Cargo.toml",
		"code/packages/rust/wasm-module-encoder/Cargo.toml",
		"code/packages/rust/wasm-types/Cargo.toml",
		"code/packages/rust/wasm-opcodes/Cargo.toml",
		"code/packages/rust/wasm-leb128/Cargo.toml",
		"code/packages/rust/wasm-module-parser/Cargo.toml",
	}
	historicalUnixWasmCompilerTrees = []string{
		historicalUnixWasmCompilerRoot + "/src",
		"code/packages/rust/wasm-wast-parser/src",
		"code/packages/rust/wasm-module-encoder/src",
		"code/packages/rust/wasm-types/src",
		"code/packages/rust/wasm-opcodes/src",
		"code/packages/rust/wasm-leb128/src",
		"code/packages/rust/wasm-module-parser/src",
	}
	osArchitectureProfilesPath          = "code/specs/fixtures/os-architecture-v1/profiles.json"
	osArchitectureVerifyPath            = "code/specs/fixtures/os-architecture-v1/verify_profiles.mjs"
	osArchitecturePythonVerifyPath      = "code/specs/fixtures/os-architecture-v1/test-adapters/python/verify_profiles.py"
	osArchitectureGoConformancePath     = "code/specs/fixtures/os-architecture-v1/test-adapters/go/conformance.go"
	virtualIOFixturePath                = "code/specs/fixtures/virtual-io-v1/cases.json"
	virtualIOGoReplayPath               = "code/specs/fixtures/virtual-io-v1/test-adapters/go/replay.go"
	virtualIOPythonReplayPath           = "code/specs/fixtures/virtual-io-v1/test-adapters/python/replay.py"
	openFileDescriptionFixturePath      = "code/specs/fixtures/open-file-description-v1/descriptors.json"
	openFileDescriptionPythonReplayPath = "code/specs/fixtures/open-file-description-v1/test-adapters/python/replay.py"
	processTableFixturePath             = "code/specs/fixtures/process-table-v1/processes.json"
	processTablePythonReplayPath        = "code/specs/fixtures/process-table-v1/test-adapters/python/replay.py"
	gmnaaBatchFixturePath               = "code/specs/fixtures/gmnaa-batch-monitor-v1/batches.json"
	gmnaaGoReplayPath                   = "code/specs/fixtures/gmnaa-batch-monitor-v1/test-adapters/go/replay.go"
	virtualDeadlineFixturePath          = "code/specs/fixtures/virtual-deadline-queue-v2/timers.json"
	virtualDeadlinePythonReplayPath     = "code/specs/fixtures/virtual-deadline-queue-v2/test-adapters/python/replay.py"
	sleeperWakeupFixturePath            = "code/specs/fixtures/sleeper-wakeup-v1/cases.json"
	sleeperWakeupPythonReplayPath       = "code/specs/fixtures/sleeper-wakeup-v1/test-adapters/python/replay.py"
	sleeperWakeupPythonMachinePath      = "code/specs/fixtures/sleeper-wakeup-v1/test-adapters/python/verify_machine.py"
	goRiscvD05FixtureInputPath          = "code/specs/fixtures/go-riscv-d05-v1/input.json"
	goRiscvD05FixtureTracePath          = "code/specs/fixtures/go-riscv-d05-v1/expected_trace.json"
	goRiscvD05FixtureAdapterPath        = "code/specs/fixtures/go-riscv-d05-v1/test-adapters/go/main.go"
	goRiscvD05FixturePaths              = []string{goRiscvD05FixtureInputPath, goRiscvD05FixtureTracePath, goRiscvD05FixtureAdapterPath}
	riscvD05InputPath                   = goRiscvD05FixtureInputPath
	riscvD05TypeScriptAdapterPath       = "code/specs/fixtures/go-riscv-d05-v1/test-adapters/typescript/adapter.test.ts"
	goRiscvDmemReadyInputPath           = "code/specs/fixtures/go-riscv-dmem-ready-v1/input.json"
	goRiscvDmemReadyOraclePath          = "code/specs/fixtures/go-riscv-dmem-ready-v1/expected_oracle.json"
	goRiscvDmemReadyTracePath           = "code/specs/fixtures/go-riscv-dmem-ready-v1/expected_trace.json"
	goRiscvDmemReadyAdapterPath         = "code/specs/fixtures/go-riscv-dmem-ready-v1/test-adapters/go/main.go"
	goRiscvDmemReadyPackagePaths        = []string{goRiscvDmemReadyInputPath, goRiscvDmemReadyOraclePath, goRiscvDmemReadyTracePath, goRiscvDmemReadyAdapterPath}
	goRiscvDmemReadyFixturePaths        = goRiscvDmemReadyPackagePaths
	rustRiscvDmemReadyPaths             = []string{goRiscvDmemReadyInputPath, goRiscvDmemReadyOraclePath}
	goRiscvTopologyInputPath            = "code/specs/fixtures/rv32i-topology-v1/input.json"
	goRiscvTopologyAdapterPath          = "code/specs/fixtures/rv32i-topology-v1/test-adapters/go/main.go"
	goRiscvTopologyFixturePaths         = []string{goRiscvTopologyInputPath, goRiscvTopologyAdapterPath}
	rv32iBranchDepthInputPath           = "code/specs/fixtures/rv32i-branch-depth-v1/input.json"
	rv32iBranchDepthGoAdapterPath       = "code/specs/fixtures/rv32i-branch-depth-v1/test-adapters/go/main.go"
	rv32iBranchDepthGoPaths             = []string{rv32iBranchDepthInputPath, rv32iBranchDepthGoAdapterPath}
	osMachineBoardsPath                 = "code/specs/fixtures/os-machine-v1/boards.json"
	osMachineVerifyPath                 = "code/specs/fixtures/os-machine-v1/verify_boards.mjs"
	osMachineRiscvPath                  = "code/specs/fixtures/os-machine-v1/riscv.json"
	osMachineRiscvVerifyPath            = "code/specs/fixtures/os-machine-v1/verify_riscv.test.ts"
	// kilnToolchainPinPaths are the pin sources Kiln's committed
	// code/kiln/legacy/toolchains.json is checked against by its drift test
	// (realpolicy_test.go). A toolchain bump that edits only these files must
	// still re-run Kiln's tests, or the drift goes unnoticed until the next
	// Kiln change (#19269 bumped Rust without touching toolchains.json).
	kilnToolchainPinPaths = []string{
		"mise.toml",
		"code/specs/data/toolchain-pins.json",
		".github/workflows/ci.yml",
	}
	// landingPortfolioStatsPaths is the generated statistics file the landing
	// page's Forme render stage reads at build time (PF-012). It lives in
	// code/sites/data/, outside the site's package root, so without a row a
	// stats refresh would rebuild nothing and the deployed page would go stale.
	landingPortfolioStatsPaths = []string{"code/sites/data/portfolio-stats.json"}
	// goFuzzReferenceVectorPaths is the Go fuzz engine's generated oracle table
	// (820 vectors from scripts/fuzz_conformance.py). java/test-bootstrap's
	// ReferenceVectorsTest parses this Go source file directly, so an edit to it
	// must re-run the Java tests too (VER06f); csharp/test-bootstrap's
	// FuzzReferenceVectorsTests (VER06h), ruby/test_bootstrap's
	// test_fuzz_vectors.rb (VER06i) and c/test-bootstrap's test_fuzz_vectors.c
	// (VER06j, scans it line by line), perl/test-bootstrap's t/11-fuzz-mutate.t
	// (VER06q), lua/test_bootstrap's test_fuzz_vectors.lua (VER06p) and
	// elixir/test_bootstrap's fuzz_corpus_test.exs (VER06n) read it the same way;
	// so does cpp/test-bootstrap's test_fuzz_vectors.cpp (VER06k), through the
	// C++ API, and swift/test-bootstrap's FuzzReferenceVectorsTests (VER06l)
	// reads it too.
	goFuzzReferenceVectorPaths = []string{"code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go"}
	// vosGrammarPaths are the grammar pairs vos-manifest and vos-link embed with
	// include_str! (VOS-033); vosShapeGrammarPaths the Rust lexical pair
	// vos-shape-check embeds. Neither is a Cargo edge, so without a row an edit
	// to them runs no test (VOS-D058).
	vosGrammarPaths = []string{
		"code/grammars/vos_contract",
		"code/grammars/vos_document",
	}
	// pifGrammarPaths are what rust/pif-grammar embeds with include_str! (PIF-001):
	// the canonical Proof Interchange Format grammar pair and the VER32 spec whose
	// section 4.6 its worked-example fixture is compared with. Neither is a Cargo
	// edge, so without a row an edit to them runs no test.
	pifGrammarPaths = []string{
		"code/grammars/pif",
		"code/specs/VER32-proof-interchange-format.md",
	}
	// adlPreludePifPaths are the PIF files read by rust/adl-prelude's
	// kernel and printer tests. They are test inputs, not Cargo dependency edges.
	adlPreludePifPaths = []string{
		"code/specs/data/pif/prelude.pif",
		"code/specs/data/pif/adl-core.pif",
		"code/specs/data/pif/adl-nat.pif",
		"code/specs/data/pif/adl-int.pif",
		"code/specs/data/pif/adl-int-additive.pif",
		"code/specs/data/pif/adl-int-multiplicative.pif",
		"code/specs/data/pif/adl-order.pif",
	}
	// vosToolPaths are the sources a VOS implementation's BUILD reads or runs outside its own
	// Cargo edges (VOS-D066): `vos-link check-doc` (a standalone cargo root, run by manifest
	// path) with the crates it and `vos-shape-check` are built from, the evidence generator
	// (`cargo run -p coding_adventures_warrant_grammar --example gen_evidence`) with its
	// crates, the capability analyzer, and the two vos_* grammars vos-manifest embeds.  The
	// list is the `cargo tree -e normal` closure of those tools on the day it was written;
	// it covers no tool a BUILD does not run and does not follow a later new dependency
	// (TestVosToolPathsAreWorkspaceCrates only checks that each directory exists).
	// The implementation's own generated document is added per row (vosImplementationRow).
	vosToolPaths = []string{
		"code/programs/rust/vos-link",
		"code/packages/rust/vos-manifest",
		"code/packages/rust/vos-shape-check",
		"code/packages/rust/warrant-grammar",
		"code/packages/rust/ca-capability-analyzer",
		"code/packages/rust/sha256",
		"code/packages/rust/test-bootstrap",
		"code/packages/rust/zeroize",
		"code/packages/rust/grammar-tools",
		"code/packages/rust/directed-graph",
		"code/packages/rust/graph",
		"code/packages/rust/lexer",
		"code/packages/rust/parser",
		"code/packages/rust/state-machine",
		"code/packages/rust/toml-lexer",
		"code/packages/rust/toml-parser",
		// VOS-039a: vos-link reads the evidence manifest with bounded-json.
		"code/packages/rust/bounded-json",
		"code/grammars/vos_contract",
		"code/grammars/vos_document",
	}
	// vosToolFiles are shared VOS BUILD inputs that are individual files rather than
	// directories; they need exact-path matching so file edits select every VOS consumer.
	vosToolFiles = []string{
		"code/scripts/warrant_negctl.py",
	}
	vosNegctlImplementationCrates = map[string]bool{
		"vos-pool-any":        true,
		"vos-pool-bitmap":     true,
		"vos-sched-any":       true,
		"vos-sched-fp-bitmap": true,
		"vos-sched-rr":        true,
	}
	// vosContractSatPaths are what a contract crate's BUILD runs ONLY when its vos.toml says
	// `sat = "model"` (VOS-040c, VOS31 10.1 and 10.4): the host model-SAT lane,
	// `cargo run --release --manifest-path ../../../programs/rust/vos-model-sat/Cargo.toml -- check .`,
	// and the three crates it solves and checks with.  They are NOT Cargo edges of the contract
	// crate, so without them a solver edit never re-runs the lane's check (a "selection gap").
	// They are a SEPARATE list used only by vosContractRow, never appended to vosToolPaths: the
	// implementation crates and vos-probe-ready run no SAT line, and a solver edit must not
	// reselect them.  Their other crates (sha256, warrant-grammar, vos-link, vos-manifest,
	// vos-shape-check) are already in vosToolPaths, which the contract row keeps.
	vosContractSatPaths = []string{
		"code/programs/rust/vos-model-sat",
		"code/packages/rust/bit-blaster",
		"code/packages/rust/cdcl-sat",
		"code/packages/rust/drat-check",
	}
	// vosCapacityProbePaths are the files the capacity probe's BUILD reads outside its Cargo
	// edges (VOS-028b): `check` re-runs and validates the committed results file, `table --check`
	// compares the generated block of the VOS30 spec with it, and the two Warrant documents
	// (the fixture's and the real scheduler's) are what its E1 rows digest.
	vosCapacityProbePaths = []string{
		"code/specs/data/vos30-capacity-results.json",
		"code/specs/VOS30-proof-route-and-capacity.md",
		"code/specs/vos-probe-ready.warrant",
		"code/specs/vos-sched-fp-bitmap.warrant",
	}
	// vosPublishGlobs are exactly isVosPublishInput as globs: the two files `vos-link check-publish`
	// reads in every direct `vos-*` child of the two Rust roots (VOS-D104).
	vosPublishGlobs = []string{
		"code/packages/rust/vos-*/Cargo.toml",
		"code/packages/rust/vos-*/vos.toml",
		"code/programs/rust/vos-*/Cargo.toml",
		"code/programs/rust/vos-*/vos.toml",
	}
	vosShapeGrammarPaths = []string{
		"code/grammars/rust/rust1.97.0-e2021.tokens",
		"code/grammars/rust/rust1.97.0-e2024.tokens",
	}
	testBootstrapPaths = []string{
		"code/specs/fixtures/test-bootstrap-v1",
		"code/scripts/tfv.py",
		"code/scripts/bootstrap_harness_conformance.py",
	}
	// pbtV1CorpusPaths is the shared property-engine conformance corpus
	// (VER05 section 6). python/test-bootstrap's tests/test_pbt_corpus.py reads
	// cases.json from the repository root, so an edit selects that package;
	// go/test-bootstrap's pbt/corpus_test.go reads the same file (VER05d), and so
	// does java/test-bootstrap's CorpusConformanceTest (VER05e);
	// kotlin/test-bootstrap (VER05f), csharp/test-bootstrap (VER05g), c/test-bootstrap (VER05i) and
	// ruby/test_bootstrap's test_corpus_conformance.rb (VER05h),
	// fsharp/test-bootstrap's FsCorpusRunner (VER05l) read it too; so does
	// ocaml/test-bootstrap, which embeds cases.json as test/corpus_data.ml,
	// cmp-checks that module against it in BUILD (VER05q).
	// swift/test-bootstrap's CorpusConformanceTests (VER05k),
	// ruby/test_bootstrap's test_corpus_conformance.rb (VER05h),
	// lua/test_bootstrap's test_corpus_conformance.lua (VER05o),
	// elixir/test_bootstrap's corpus_conformance_test.exs (VER05m) and
	// fsharp/test-bootstrap's FsCorpusRunner (VER05l) read it too.
	// fuzz-v1 is read by ruby/test_bootstrap's test_fuzz_corpus.rb (VER06i) and
	// lua/test_bootstrap's test_fuzz_corpus.lua (VER06p) and elixir/test_bootstrap's
	// fuzz_corpus_test.exs (VER06n) and
	// swift/test-bootstrap's FuzzCorpusConformanceTests (VER06l). Its BUILD
	// also runs the two Python conformance scripts, which have exact-path rows.
	pbtV1CorpusPaths = []string{"code/specs/fixtures/pbt-v1"}
	// pbtInputPaths adds what validates the corpus. The python/test-bootstrap
	// BUILD runs the independent validator and its falsification tests (issue
	// #21974 moved pbt conformance out of the repo-wide metadata step), so an
	// edit to any of these files must select it, or the validator could change
	// without anything running it. tfv.py is the validator's only import
	// beyond the standard library (it also appears in testBootstrapPaths).
	pbtInputPaths = []string{
		"code/specs/fixtures/pbt-v1",
		"code/scripts/pbt_conformance.py",
		"code/scripts/tests/test_pbt_conformance.py",
		"code/scripts/tfv.py",
	}
	// Dart's package tests decode only these JSON corpus files, not TFV.
	dartPbtV1CasesPath  = "code/specs/fixtures/pbt-v1/cases.json"
	dartFuzzV1CasesPath = "code/specs/fixtures/fuzz-v1/cases.json"
	// fuzzV1CorpusPaths is the shared fuzz-engine conformance corpus (VER06
	// section 8). python/test-bootstrap's tests/test_fuzz_corpus.py and
	// go/test-bootstrap's fuzz/corpus_test.go read cases.json from the
	// repository root, so an edit selects those packages; so do
	// java/test-bootstrap, kotlin/test-bootstrap, csharp/test-bootstrap and
	// c/test-bootstrap (test_fuzz_corpus.c, VER06j), cpp/test-bootstrap
	// (test_fuzz_corpus.cpp, VER06k), ruby/test_bootstrap (VER06i),
	// elixir/test_bootstrap (fuzz_corpus_test.exs, VER06n), lua/test_bootstrap
	// (test_fuzz_corpus.lua, VER06p) and perl/test-bootstrap (t/12-fuzz-corpus.t,
	// VER06q).
	fuzzV1CorpusPaths = []string{"code/specs/fixtures/fuzz-v1"}
	// trigReferenceCorpusPaths is the bit-exact TRIG-REF-1 conformance corpus
	// (PHY00a section 6). Every converged trig port's tests decode it, so an
	// edit to any of its files selects each converted port. Python, Rust and
	// TypeScript adopted it in TC-2, C++ in TC-5; each later slice adds one consumer row.
	trigReferenceCorpusPaths = []string{"code/specs/fixtures/trig-reference-v1"}
	// trigReferenceInputPaths adds what regenerates and validates the corpus. The
	// python/trig BUILD runs the generator's --check (byte-for-byte regeneration, the
	// sensitivity gates and the C/Rust/bc cross-checks) and the validator tests, so
	// an edit to any of these files must select it, or the generator could change
	// without anything running it.
	trigReferenceInputPaths = []string{
		"code/specs/fixtures/trig-reference-v1",
		"code/scripts/generate_trig_reference_fixture.py",
		"code/scripts/generate_trig_reference_dart_fixtures.py",
		"code/scripts/trig_ref_exact.py",
		"code/scripts/trig_ref_softfloat.py",
		"code/scripts/trig_reference_xcheck",
		"code/scripts/tests/test_trig_reference_fixture.py",
		"code/scripts/tests/test_trig_reference_dart_fixtures.py",
	}

	rngCorpusPaths = []string{"code/specs/fixtures/rng-v1"}
	// rngInputPaths adds what validates the corpus. The python/rng BUILD runs
	// the independent validator and its falsification tests (issue #21974
	// moved rng conformance out of the repo-wide metadata step), so an edit
	// to any of these files must select it, or the validator could change
	// without anything running it.
	rngInputPaths = []string{
		"code/specs/fixtures/rng-v1",
		"code/scripts/rng_conformance.py",
		"code/scripts/tests/test_rng_conformance.py",
	}
	networkSimulationFixturePaths = []string{
		"code/specs/fixtures/network-simulation-v1/schema.json",
		"code/specs/fixtures/network-simulation-v1/cases.json",
		"code/specs/fixtures/network-simulation-v1/invalid.json",
	}
	fenwickTreeContractPaths           = []string{"code/specs/DT06-fenwick-tree.md", "code/specs/fixtures/fenwick-tree-v1"}
	dt17HashFunctionsPaths             = []string{"code/specs/DT17-hash-functions.md", "code/specs/DT17b-hash-functions-dart-profile.md", "code/specs/fixtures/hash-functions-v1"}
	microbenchmarkPairsFixturePath     = "code/specs/fixtures/microbenchmark-pairs-v1.json"
	historicalWebVectorsPath           = "code/specs/fixtures/historical-web-v1/vectors.json"
	wasmMicrobenchmarkConsumerPath     = "code/tests/wasm-microbenchmark-consumer/consumer.mjs"
	historicalWebHTML2ParagraphsPath   = "code/specs/fixtures/historical-web-html2-paragraphs-v1/vectors.json"
	historicalWebHTTP10RequestLinePath = "code/specs/fixtures/historical-web-http10-request-line-v1/vectors.json"
	historicalWebHTTP10StatusLinePath  = "code/specs/fixtures/historical-web-http10-status-line-v1/vectors.json"
	historicalWebTwigHTTP09SourcePath  = "code/packages/twig/historical-web/http09.tw"
	pbtConformanceScriptPath           = "code/scripts/pbt_conformance.py"
	fuzzConformanceScriptPath          = "code/scripts/fuzz_conformance.py"
	tls13HkdfLabelCasesPath            = "code/packages/rust/tls13-hkdf-label/tests/fixtures/cases.json"
	tls13HkdfLabelOraclePath           = "code/packages/rust/tls13-hkdf-label/tests/fixtures/hkdf_label_oracle.py"
	tlsLimbArithmeticCasesPath         = "code/specs/data/tls-fixed-width-limb-arithmetic/cases.json"
	tlsLimbArithmeticOraclePath        = "code/specs/data/tls-fixed-width-limb-arithmetic/oracle.py"
	tlsLimbMultiplyCasesPath           = "code/specs/data/tls-fixed-width-limb-multiply/cases.json"
	tlsLimbMultiplyOraclePath          = "code/specs/data/tls-fixed-width-limb-multiply/oracle.py"
	tlsP256FieldCasesPath              = "code/specs/data/tls-p256-field-add-sub/cases.json"
	tlsP256FieldOraclePath             = "code/specs/data/tls-p256-field-add-sub/oracle.py"
	tlsP256FieldMulCasesPath           = "code/specs/data/tls-p256-field-mul/cases.json"
	tlsP256FieldMulOraclePath          = "code/specs/data/tls-p256-field-mul/oracle.py"
	fixedPointInputPaths               = []string{
		".cargo/config.toml",
		"code/packages/rust/.cargo/config.toml",
		"code/packages/rust/Cargo.lock",
		"code/packages/rust/Cargo.toml",
		"code/specs/fixed-point.warrant",
		"code/specs/fixtures/fixed-point-q16-v1/cases.json",
	}
	// The verifier BUILD recipes explicitly register these tree roots; all
	// other repository inputs remain file-only.
	fixedPointSourceTreePaths = []string{
		"code/packages/rust/fixed-point/src",
	}
	fixedPointEvidenceTreePaths = []string{
		"code/packages/rust/fixed-point/evidence",
	}
	rustWorkspaceCargoInputs = []string{
		".cargo/config.toml",
		"code/packages/rust/.cargo/config.toml",
		"code/packages/rust/Cargo.lock",
		"code/packages/rust/Cargo.toml",
	}
	fixedPointBindingsInput      = "code/packages/rust/fixed-point/evidence.bindings"
	fixedPointReporterFileInputs = append(append([]string{}, []string{
		"code/packages/rust/fixed-point/Cargo.toml",
		"code/packages/rust/fixed-point/effect_certificate.json",
		fixedPointBindingsInput,
		"code/packages/rust/fixed-point/assurance-profile.json",
		"code/specs/fixed-point.warrant",
	}...), rustWorkspaceCargoInputs...)
	fixedPointWarrantIRFileInputs = append(append([]string{}, []string{
		"code/packages/rust/fixed-point/Cargo.toml",
		fixedPointBindingsInput,
		"code/specs/fixed-point.warrant",
	}...), rustWorkspaceCargoInputs...)
	fixedPointReporterTreePaths = append(append([]string{}, fixedPointSourceTreePaths...), fixedPointEvidenceTreePaths...)
	// caAssuranceCompileInputPaths is the exact registry file compiled into
	// rust/ca-assurance-report by include_str!. Runtime lane loading is a
	// separate reader contract and is intentionally not broadened here.
	caAssuranceCompileInputPaths = []string{caAssuranceCompileInputPath}
	fixedPointWarrantIRTreePaths = append([]string{}, fixedPointSourceTreePaths...)
	fixedPointReporterInputs     = append(append([]string{}, fixedPointReporterFileInputs...), fixedPointReporterTreePaths...)
	fixedPointWarrantIRInputs    = append(append([]string{}, fixedPointWarrantIRFileInputs...), fixedPointWarrantIRTreePaths...)
	dt18HashMapPaths             = []string{"code/specs/DT18-hash-map.md", "code/specs/DT18-hash-map-dart-profile.md", "code/specs/fixtures/hash-map-v1"}
	swiftHashMapFixtureInputs    = []string{"code/specs/fixtures/hash-map-v1/cases.json"}
	gameClockInputPaths          = []string{
		".cargo/config.toml",
		"code/packages/rust/.cargo/config.toml",
		"code/packages/rust/Cargo.lock",
		"code/packages/rust/Cargo.toml",
		"code/specs/fixtures/game-clock-v1/cases.json",
		"code/specs/game-clock.warrant",
	}
	typescriptGameClockCorpusPaths       = []string{"code/specs/fixtures/game-clock-v1"}
	gameInputFrameV1Paths                = []string{"code/specs/fixtures/game-input-frame-v1"}
	nandFlashFixturePath                 = "code/specs/fixtures/database-media-v1/nand-flash.json"
	nandPageProgramCutsFixturePath       = "code/specs/fixtures/database-media-v1/nand-page-program-cuts.json"
	nandBlockEraseCutsFixturePath        = "code/specs/fixtures/database-media-v1/nand-block-erase-cuts.json"
	hddSimulatorFixturePath              = "code/specs/fixtures/database-media-v1/hdd-simulator.json"
	hddWriteCrashCutsFixturePath         = "code/specs/fixtures/database-media-v1/hdd-write-crash-cuts.json"
	nandReadFaultScheduleFixturePath     = "code/specs/fixtures/database-media-v1/nand-read-fault-schedule.json"
	nandFactoryBadBlocksFixturePath      = "code/specs/fixtures/database-media-v1/nand-factory-bad-blocks.json"
	ftlEraseBudgetFixturePath            = "code/specs/fixtures/database-media-v1/ftl-erase-budget.json"
	ftlAllocationRetirementFixturePath   = "code/specs/fixtures/database-media-v1/ftl-allocation-retirement.json"
	ftlPageMapFixturePath                = "code/specs/fixtures/database-media-v1/ftl-page-map.json"
	ftlPageReclamationFixturePath        = "code/specs/fixtures/database-media-v1/ftl-page-reclamation.json"
	ftlEraseVictimFixturePath            = "code/specs/fixtures/database-media-v1/ftl-erase-victim.json"
	ftlCopyAwareVictimFixturePath        = "code/specs/fixtures/database-media-v1/ftl-copy-aware-victim.json"
	ftlEvacuationPlanFixturePath         = "code/specs/fixtures/database-media-v1/ftl-evacuation-plan.json"
	ftlRetirementDrainPlanFixturePath    = "code/specs/fixtures/database-media-v1/ftl-retirement-drain-plan.json"
	ftlNANDRelocationFixturePath         = "code/specs/fixtures/database-media-v1/ftl-nand-relocation.json"
	ftlBlockReclamationFixturePath       = "code/specs/fixtures/database-media-v1/ftl-block-reclamation.json"
	ftlLivePageCopyFixturePath           = "code/specs/fixtures/database-media-v1/ftl-live-page-copy.json"
	ftlEvacuationFixturePath             = "code/specs/fixtures/database-media-v1/ftl-evacuation.json"
	nandFlashFixtureInputs               = []string{nandFlashFixturePath}
	nandPageProgramCutsFixtureInputs     = []string{nandPageProgramCutsFixturePath}
	nandBlockEraseCutsFixtureInputs      = []string{nandBlockEraseCutsFixturePath}
	hddSimulatorFixtureInputs            = []string{hddSimulatorFixturePath}
	hddWriteCrashCutsFixtureInputs       = []string{hddWriteCrashCutsFixturePath}
	nandReadFaultScheduleFixtureInputs   = []string{nandReadFaultScheduleFixturePath}
	nandFactoryBadBlocksFixtureInputs    = []string{nandFactoryBadBlocksFixturePath}
	ftlEraseBudgetFixtureInputs          = []string{ftlEraseBudgetFixturePath}
	ftlAllocationRetirementFixtureInputs = []string{ftlAllocationRetirementFixturePath, nandFactoryBadBlocksFixturePath}
	ftlPageMapFixtureInputs              = []string{ftlPageMapFixturePath, ftlPageReclamationFixturePath}
	ftlEraseVictimFixtureInputs          = []string{ftlCopyAwareVictimFixturePath, ftlEraseVictimFixturePath}
	ftlEvacuationPlanFixtureInputs       = []string{ftlEvacuationPlanFixturePath, ftlRetirementDrainPlanFixturePath}
	ftlNANDRelocationFixtureInputs       = []string{ftlBlockReclamationFixturePath, ftlEvacuationFixturePath, ftlLivePageCopyFixturePath, ftlNANDRelocationFixturePath}
	typescriptGameInputFrameInputs       = []string{
		".cargo/config.toml",
		"code/packages/rust/.cargo/config.toml",
		"code/packages/rust/Cargo.lock",
		"code/packages/rust/Cargo.toml",
		"code/packages/typescript/tsconfig.base.json",
		"code/specs/fixtures/game-input-frame-v1/cases.json",
	}
	biquadSosFixturePaths  = []string{"code/specs/fixtures/biquad-sos-v1"}
	hamurabiCorpusPaths    = []string{"code/specs/fixtures/hamurabi-v1"}
	lunarLanderCorpusPaths = []string{"code/specs/fixtures/lunar-lander-v1"}
	// VER04z G1: the shared source/layout fixtures. Rust's warrant-layout-dump
	// --check and Go's warrant-syntax tests both read them.
	warrantLayoutFixturePaths = []string{"code/specs/fixtures/warrant-layout-v1"}
	warrantGrammarPaths       = []string{
		"code/grammars/warrant",
		"code/specs/fixtures/warrant-syntax-v1",
		"code/specs/fixtures/warrant-syntax-v2",
		"code/specs/fixtures/warrant-profile-algorithm-v1",
		"code/specs/fixtures/warrant-profile-machine-check-v1",
		"code/specs/fixtures/warrant-vectors-synthetic-v1",
		"code/scripts/warrant_syntax_corpus.py",
		"code/scripts/tests/test_warrant_syntax_corpus.py",
		// WD-HARN1c: the shared negative-control checker and its tests, which
		// warrant-grammar's BUILD runs (the tests are the Windows-executed proof
		// that the check's bail-out and plan rules work).  A script edit selects
		// only this package, not every adopter that calls the script.
		"code/scripts/warrant_negctl.py",
		"code/scripts/tests/test_warrant_negctl.py",
		"code/scripts/tests/test_warrant_negctl_exact.py",
		"code/scripts/warrant_prebuilt.py",
		"code/scripts/warrant_prebuilt_runner.py",
		"code/scripts/tests/test_warrant_prebuilt.py",
		"code/scripts/tests/fixtures/d174-vos-sched-fp-bitmap/test-manifest.json",
		"code/scripts/warrant_process_linux.py",
		"code/scripts/tests/test_warrant_process_linux.py",
		"code/scripts/warrant_process_windows.py",
		"code/scripts/tests/test_warrant_process_windows.py",
		"code/scripts/warrant_lease_windows.py",
		"code/scripts/tests/test_warrant_lease_windows.py",
		// The prebuilt supervisor imports the shared kill-on-close Job helper.
		"code/scripts/adj_stdlib_provenance.py",
		"code/scripts/tfv.py",
		"code/specs/VER04-warrant-language.md",
		"code/specs/VER04a-warrant-source-admission.md",
		"code/specs/VER04p-warrant-floats.md",
		// tests/bits_checker.rs compares the section 3.1 example with its fixture.
		"code/specs/VER04w-warrant-bits.md",
		"code/scripts/ver04p_domain_witnesses.py",
		"code/scripts/tests/test_ver04p_domain_witnesses.py",
		"code/specs/ct-compare.warrant",
		"code/specs/board-vm-crc.warrant",
		"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.schema.json",
		// BVMS-43: v0_compat reads each table fixture and its generated package
		// copy while checking the table-aware evidence harness.
		"code/specs/fixtures/board-vm-crc16-v1/crc16-singletons.tfv",
		"code/packages/rust/board-vm-protocol/tests/generated/tables/crc16_singletons.tfv",
		// The combined BVMS-43 integration sweep also reads the IR adopter's
		// tables and checks the copies embedded in its package.
		"code/specs/fixtures/board-vm-ir-v1/call-u8.tfv",
		"code/specs/fixtures/board-vm-ir-v1/call-u16.tfv",
		"code/packages/rust/board-vm-ir/tests/generated/tables/call_u8.tfv",
		"code/packages/rust/board-vm-ir/tests/generated/tables/call_u16.tfv",
		"code/specs/board-vm-ir.warrant",
		"code/packages/rust/board-vm-ir/evidence.bindings",
	}
	// BVMS-43 direct file inputs for the shared warrant-grammar compatibility
	// sweep. Keep this list exact; adopter-specific routes may select their own
	// consumers independently.
	warrantGrammarBoardVMTablePaths = []string{
		"code/specs/fixtures/board-vm-crc16-v1/crc16-singletons.tfv",
		"code/packages/rust/board-vm-protocol/tests/generated/tables/crc16_singletons.tfv",
		"code/specs/fixtures/board-vm-ir-v1/call-u8.tfv",
		"code/specs/fixtures/board-vm-ir-v1/call-u16.tfv",
		"code/packages/rust/board-vm-ir/tests/generated/tables/call_u8.tfv",
		"code/packages/rust/board-vm-ir/tests/generated/tables/call_u16.tfv",
	}
	warrantGrammarBoardVMAdopterPaths = []string{
		"code/specs/board-vm-ir.warrant",
		"code/packages/rust/board-vm-ir/evidence.bindings",
	}
	warrantGrammarBoardVMCompatPaths = append(append([]string{}, warrantGrammarBoardVMAdopterPaths...), warrantGrammarBoardVMTablePaths...)
	warrantGrammarTreePaths          = []string{
		"code/grammars/warrant",
		"code/specs/fixtures/warrant-syntax-v1",
		"code/specs/fixtures/warrant-syntax-v2",
		"code/specs/fixtures/warrant-profile-algorithm-v1",
		"code/specs/fixtures/warrant-profile-machine-check-v1",
		"code/specs/fixtures/warrant-vectors-synthetic-v1",
	}
	warrantGrammarReaderGlobs = []string{
		warrantDocumentGlob,
		"code/packages/rust/?*/evidence.bindings",
		"code/packages/rust/?*/tests/generated/*.rs",
		warrantContractsDir,
		warrantContractsDir + "/**",
	}
	// warrantConformanceFixture is the shared runner conformance fixture
	// (VER04i 9.1, WD-100). Every lane's runner package runs all of its cases
	// in its own tests, so an edit to any case selects each runner package.
	// The ct-compare pilots do not read it: their BUILD runs the corpus, not
	// the runner's own tests.
	warrantConformanceFixture = "code/specs/fixtures/warrant-corpus-conformance-v1"
	// warrantPythonLaneInputs are the files the Python Warrant lane reads
	// from outside its own package: the spec the corpus was compiled from,
	// the corpus itself and its consumer registry. The ct-compare package's
	// BUILD re-runs the corpus and fails when its committed manifest drifted,
	// and the runner package's own tests run the real corpus once.
	warrantPythonLaneInputs = []string{
		"code/specs/ct-compare.warrant",
		"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
	}
	// warrantPythonRunnerPackage is the shared runner. ct-compare installs it
	// editable from a sibling directory (a dev dependency, not a graph edge),
	// so an edit to the runner must select the pilot lane explicitly.
	warrantPythonRunnerPackage   = "code/packages/python/warrant-corpus"
	warrantPythonLaneCorpusPaths = append(append([]string{}, warrantPythonLaneInputs...), warrantConformanceFixture)
	warrantPythonLanePilotPaths  = append(append([]string{}, warrantPythonLaneInputs...), warrantPythonRunnerPackage)
	// The TypeScript Warrant lane (WD-102) reads the same spec, corpus and
	// registry. Its ct-compare BUILD re-runs the corpus, fails when the
	// committed manifest drifted and validates it; the runner package's own
	// tests run the real corpus once.
	warrantTypeScriptLaneInputs = warrantPythonLaneInputs
	// warrantTypeScriptRunnerPackage is the shared runner. ct-compare names it
	// as a file: devDependency, which is a graph edge, but the committed
	// manifest embeds the runner's source digest, so the pilot is selected by
	// an explicit prefix too: the selection must not depend on the dependency
	// resolver noticing a dev-only edge.
	warrantTypeScriptRunnerPackage   = "code/packages/typescript/warrant-corpus"
	warrantTypeScriptLaneCorpusPaths = append(append([]string{}, warrantTypeScriptLaneInputs...), warrantConformanceFixture)
	warrantTypeScriptLanePilotPaths  = append(append([]string{}, warrantTypeScriptLaneInputs...), warrantTypeScriptRunnerPackage)
	// The Go Warrant lane (WD-103) reads the same spec, corpus and registry. Its
	// ct-compare BUILD re-runs the corpus, fails when the committed manifest
	// drifted, proves every negative control and validates the manifest; the
	// runner package's own tests run the real corpus once.
	warrantGoLaneInputs = warrantPythonLaneInputs
	// warrantGoRunnerPackage is the shared runner. ct-compare's go.mod requires
	// it (a graph edge), but the committed manifest embeds the runner's source
	// digest, so the pilot is selected by an explicit prefix too: the selection
	// must not depend on the dependency resolver noticing the edge.
	warrantGoRunnerPackage   = "code/packages/go/warrant-corpus"
	warrantGoLaneCorpusPaths = append(append([]string{}, warrantGoLaneInputs...), warrantConformanceFixture)
	warrantGoLanePilotPaths  = append(append([]string{}, warrantGoLaneInputs...), warrantGoRunnerPackage)
	// warrantOracleCargoConfig is the Cargo configuration explicitly passed by
	// the CRC model checker when it regenerates from a temporary mirror.
	warrantOracleCargoConfig = "code/packages/rust/.cargo/config.toml"
	// warrantOraclePaths are the files the independent Warrant oracle
	// (python/warrant-oracle, VER04r section 10) reads: every adopter
	// specification it parses and the one v1 corpus it gates against. The
	// oracle re-derives everything from the source, so a change to any of
	// these files must re-run it (that is the gate of VER04r 10.4).
	warrantOraclePaths = append([]string{
		"code/specs/ct-compare.warrant",
		"code/specs/daw-timeline.warrant",
		"code/specs/gf256.warrant",
		"code/specs/wasm-leb128.warrant",
		"code/specs/logic-gates.warrant",
		"code/specs/logic-gates-basic.warrant", // LGE-S1c: the document the basic-gates fixture is generated from
		"code/specs/lzw.warrant",
		"code/specs/arithmetic.warrant",
		"code/specs/x25519.warrant",
		"code/specs/indian-music-theory.warrant",
		"code/specs/board-vm-crc.warrant",
		"code/packages/python/warrant-oracle/tests/test_board_vm_crc_reference.py",
		warrantOracleCargoConfig,
		"code/scripts/warrant_negctl.py",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		// CV2-S3d: the BUILD also runs verify-v2 on each adopter's committed v2 fixture, with
		// the Rust bindings its profile's faults are cross-checked against (the bindings of
		// every warrantAdopters row; the specs are already listed above).
	}, warrantAdopterBindings()...)
	// warrantAdopters is the table of warrant-corpus-v2 adopters (VER04r 16.10 [D32]): one
	// row per module whose committed fixture directory is checked by two packages that do
	// not contain it. rust/warrant-corpus-gen's BUILD runs the generator's --check against
	// the fixture, and python/warrant-oracle's BUILD runs verify-v2 on it, with the Rust
	// evidence.bindings whose faults= lists must equal the fixture's corpus.profile. An edit
	// to the spec, to any file of the fixture or to the bindings must select both, or a
	// stale fixture merges green (the gap D11h of VER04r 13 names). Adding an adopter is a
	// row here, the two BUILD lines (BUILD and BUILD_windows of each package) and a case in
	// warrant_corpus_v2_inputs_test.go.
	warrantAdopters = []warrantAdopter{
		{
			module:   "ct-compare",
			spec:     "code/specs/ct-compare.warrant",
			fixture:  "code/specs/fixtures/ct-compare-warrant-v2",
			bindings: "code/packages/rust/ct-compare/evidence.bindings",
		},
		{
			module:   "x25519",
			spec:     "code/specs/x25519.warrant",
			fixture:  "code/specs/fixtures/x25519-warrant-v2",
			bindings: "code/packages/rust/x25519/evidence.bindings",
		},
		{
			module:   "lzw",
			spec:     "code/specs/lzw.warrant",
			fixture:  "code/specs/fixtures/lzw-warrant-v2",
			bindings: "code/packages/rust/lzw/evidence.bindings",
		},
		{
			module:   "wasm-leb128",
			spec:     "code/specs/wasm-leb128.warrant",
			fixture:  "code/specs/fixtures/wasm-leb128-warrant-v2",
			bindings: "code/packages/rust/wasm-leb128/evidence.bindings",
		},
		{
			module:   "indian-music-theory",
			spec:     "code/specs/indian-music-theory.warrant",
			fixture:  "code/specs/fixtures/indian-music-theory-warrant-v2",
			bindings: "code/packages/rust/indian-music-theory/evidence.bindings",
		},
		{
			module:   "daw-timeline",
			spec:     "code/specs/daw-timeline.warrant",
			fixture:  "code/specs/fixtures/daw-timeline-warrant-v2",
			bindings: "code/packages/rust/daw-timeline/evidence.bindings",
		},
		{
			// LG02 section 5 (LGE-S1c): the cross-lane basic-gates corpus has NO bindings: Rust's
			// evidence is generated from logic-gates.warrant, so the generator and the oracle run
			// without --bindings and the profile is compared with evidence.bindings by
			// code/scripts/logic_gates_basic_drift.py instead (check 10).
			module:  "logic-gates-basic",
			spec:    "code/specs/logic-gates-basic.warrant",
			fixture: "code/specs/fixtures/logic-gates-basic-warrant-v2",
		},
		{
			// BVM11c: neutral CRC contract; no native evidence.bindings fault inventory.
			module:  "board-vm-crc",
			spec:    "code/specs/board-vm-crc.warrant",
			fixture: "code/specs/fixtures/board-vm-crc-warrant-v2",
		},
	}
	// warrantAcceptBlindFixture is the oracle's small synthetic corpus that the
	// generator's tests regenerate byte for byte (accept_blind, D15); it lives in
	// the oracle's directory, so only the generator needs a row for it.
	warrantAcceptBlindFixture = "code/packages/python/warrant-oracle/tests/fixtures/accept-blind-v2"
	// warrantFixedFormsFixture is the oracle's synthetic ir.fixed document and its committed
	// lowering dump (CV2-S10a). The generator's tests/fixed_parity.rs lowers the first and
	// reproduces the second byte for byte (CV2-S10b), reading both from this directory; it
	// lies in the oracle's package, so only the generator needs a row for it.
	warrantFixedFormsFixture = "code/packages/python/warrant-oracle/tests/fixtures/fixed-forms-v1"
	// warrantOmitExampleFixture is the oracle's synthetic omit_example corpus (CV2-S10-1): its
	// omit.warrant and corpus.profile are what the generator's tests/omit_example.rs
	// regenerates corpus/ from, byte for byte. It lies in the oracle's directory, so only the
	// generator needs a row for it.
	warrantOmitExampleFixture = "code/packages/python/warrant-oracle/tests/fixtures/omit-example-v2"
	// warrantTupleFormsFixture is the oracle's synthetic ir.tuple document, its profile and its four
	// committed dumps (lowering, evaluation, faults, refusals; CV2-S10t-1). The generator's
	// tests/tuple_parity.rs reproduces the dumps byte for byte (CV2-S10t-2), reading them from this
	// directory; it lies in the oracle's package, so only the generator needs a row for it.
	warrantTupleFormsFixture = "code/packages/python/warrant-oracle/tests/fixtures/tuple-forms-v1"
	// warrantFixedEvalFixture is the oracle's synthetic ir.fixed EVALUATION document, its profile and its
	// five committed dumps (lowering, evaluation, faults, values, domains; CV2-S10c-1). The generator's
	// tests/fixed_eval_parity.rs reproduces the dumps byte for byte (CV2-S10c-2), reading them from this
	// directory; it lies in the oracle's package, so only the generator needs a row for it.
	warrantFixedEvalFixture = "code/packages/python/warrant-oracle/tests/fixtures/fixed-eval-v1"
	// warrantOffByOneConsumedFixture is the oracle's synthetic off-by-one-consumed document, its
	// profile and its committed faults and refusals dumps (CV2-S10o-1). The generator's slice
	// S10o-2 reproduces the dumps byte for byte, reading them from this directory; it lies in the
	// oracle's package, so only the generator needs a row for it.
	warrantOffByOneConsumedFixture = "code/packages/python/warrant-oracle/tests/fixtures/off-by-one-consumed-v1"
	// warrantScalarFaultsFixture is the oracle's synthetic scalar-faults document, its profile and its
	// committed faults and refusals dumps (CV2-S11f-1: saturate-add, saturate-sub, shift-mask and the
	// scalar missing-error). The generator's tests/scalar_faults_parity.rs reproduces the dumps byte
	// for byte (CV2-S11f-2), reading them from this directory; it lies in the oracle's package, so
	// only the generator needs a row for it.
	warrantScalarFaultsFixture = "code/packages/python/warrant-oracle/tests/fixtures/scalar-faults-v1"
	// warrantDataFormsFixture is the oracle's synthetic ir.data document, its lowering dump and its refusals
	// dump (CV2-S11a: records, variants, Option, the four tags and the data patterns). The generator's
	// tests/data_parity.rs reproduces the lowering dump byte for byte, including its conditional `types`
	// object, and refuses every document of the refusals dump with the generator code of its row
	// (CV2-S11b), reading them from this directory; it lies in the oracle's package, so only the
	// generator needs a row for it.
	warrantDataFormsFixture = "code/packages/python/warrant-oracle/tests/fixtures/data-forms-v1"
	// warrantDataEvalFixture is the oracle's synthetic ir.data evaluation document, its profile and its six
	// committed dumps: lowering, evaluation (a suite on each stream header), faults under the gate before and
	// after the slice, values, domains and refusals (CV2-S11c-1). It is the generator's byte-parity target
	// for slice S11c-2, which reads the dumps from this directory; it lies in the oracle's package, so only
	// the generator needs a row for it.
	warrantDataEvalFixture = "code/packages/python/warrant-oracle/tests/fixtures/data-eval-v1"
	// warrantCorpusGenPaths are the inputs of the generator's --check line and of its
	// cross-package parity tests.
	warrantCorpusGenPaths = append(warrantAdopterInputs(), []string{
		warrantAcceptBlindFixture,
		warrantFixedFormsFixture,
		warrantOmitExampleFixture,
		warrantTupleFormsFixture,
		warrantFixedEvalFixture,
		warrantOffByOneConsumedFixture,
		warrantScalarFaultsFixture,
		warrantDataFormsFixture,
		warrantDataEvalFixture,
	}...)
	// warrantOracleRowPaths adds each adopter's fixture directory to the oracle's exact files.
	// warrantOracleConformanceScripts are the v1 conformance checker and its tests. The oracle's BUILD
	// runs both (VER04r 16.13 R23, S5b), beside make_conformance.py --check against the conformance
	// fixture directory, so an edit to any of them or to the fixture selects the oracle in addition to
	// the three lane runners the fixture already selects.
	warrantOracleConformanceScripts = []string{
		"code/scripts/warrant_corpus_conformance.py",
		"code/scripts/tests/test_warrant_corpus_conformance.py",
	}
	warrantOracleRowPaths = append(append(append([]string{}, warrantOraclePaths...), warrantAdopterFixtures()...),
		append([]string{warrantConformanceFixture}, warrantOracleConformanceScripts...)...)
	// warrantAssurancePaths are the shared Warrant lane artifacts the
	// assurance report validates directly (see isWarrantAssuranceInput).
	// The Kiln graph export reads them, so they must list every path the
	// predicate accepts; TestRepositoryInputPredicatesAreCoveredByDeclaredInputs
	// enforces that.
	warrantAssurancePaths = []string{
		"code/specs/ct-compare.warrant",
		"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.schema.json",
		"code/scripts/tfv.py",
	}
	vosD174Paths = []string{
		"code/scripts/warrant_prebuilt.py",
		"code/scripts/warrant_prebuilt_runner.py",
		"code/scripts/warrant_process_linux.py",
		"code/scripts/warrant_process_windows.py",
		"code/scripts/warrant_lease_windows.py",
		"code/scripts/adj_stdlib_provenance.py",
		"code/scripts/warrant_negctl.py",
		"code/scripts/tests/test_warrant_prebuilt.py",
		"code/scripts/tests/test_warrant_negctl_exact.py",
		"code/scripts/tests/fixtures/d174-vos-sched-fp-bitmap/test-manifest.json",
		"code/scripts/tests/test_warrant_process_linux.py",
		"code/scripts/tests/test_warrant_process_windows.py",
		"code/scripts/tests/test_warrant_lease_windows.py",
	}
)

// pifPreludePifPaths is the committed generator output embedded by
// rust/pif-prelude's drift test; the generator itself writes this file.
var pifPreludePifPaths = []string{"code/specs/data/pif/prelude.pif"}

// isPifPreludeInput selects only the generated PIF file embedded by the
// pif-prelude package's fixture-drift test.
func isPifPreludeInput(changed string) bool {
	return changed == pifPreludePifPaths[0]
}

const rv32iTopologyTypeScriptAdapterPath = "code/specs/fixtures/rv32i-topology-v1/test-adapters/typescript/adapter.test.ts"

const historicalWebHTML2ListsPath = "code/specs/fixtures/historical-web-html2-lists-v1/vectors.json"
const historicalWebHTML2DocumentShellPath = "code/specs/fixtures/historical-web-html2-document-shell-v1/vectors.json"
const historicalWebHTTP10HeaderFieldLinePath = "code/specs/fixtures/historical-web-http10-header-field-line-v1/vectors.json"
const historicalWebHTTP10HeaderBlockPath = "code/specs/fixtures/historical-web-http10-header-block-v1/vectors.json"
const historicalWebHTTP10ResponseHeadPath = "code/specs/fixtures/historical-web-http10-response-head-v1/vectors.json"
const historicalWebHTTP10ContentLengthPath = "code/specs/fixtures/historical-web-http10-content-length-v1/vectors.json"
const historicalWebHTTP10RequestHeadPath = "code/specs/fixtures/historical-web-http10-request-head-v1/vectors.json"
const historicalWebHTML2DecimalReferencesPath = "code/specs/fixtures/historical-web-html2-decimal-references-v1/vectors.json"

var historicalWebPythonInputPaths = []string{
	historicalWebVectorsPath,
	historicalWebHTML2ParagraphsPath,
	historicalWebHTTP10RequestLinePath,
	historicalWebHTTP10StatusLinePath,
	historicalWebHTML2ListsPath,
	historicalWebHTML2DocumentShellPath,
	historicalWebHTML2DecimalReferencesPath,
	historicalWebHTTP10HeaderFieldLinePath,
	historicalWebHTTP10HeaderBlockPath,
	historicalWebHTTP10ResponseHeadPath,
	historicalWebHTTP10ContentLengthPath,
	historicalWebHTTP10RequestHeadPath,
}

var historicalWebRustInputPaths = []string{
	historicalWebVectorsPath,
	historicalWebHTML2ParagraphsPath,
}

var historicalWebGoInputPaths = []string{
	historicalWebVectorsPath,
	historicalWebHTML2ParagraphsPath,
	historicalWebHTML2ListsPath,
	historicalWebHTTP10RequestLinePath,
	historicalWebHTTP10StatusLinePath,
	historicalWebHTTP10HeaderFieldLinePath,
	historicalWebHTTP10HeaderBlockPath,
	historicalWebHTTP10ResponseHeadPath,
	historicalWebHTTP10ContentLengthPath,
	historicalWebHTML2DocumentShellPath,
}

var openFileDescriptionPythonPaths = []string{openFileDescriptionFixturePath, openFileDescriptionPythonReplayPath}

// boardVMProtocolEvidencePaths are the exact BVM09 and BVM11 inputs consumed
// by the Rust protocol package's corpus and CRC evidence checks. The CRC v1
// fixture directory is a recursive tree because the Warrant generator resolves
// every declared table below code/specs/fixtures.
const boardVMCRC16FixtureTree = "code/specs/fixtures/board-vm-crc16-v1"

var boardVMProtocolEvidenceTreePaths = []string{boardVMCRC16FixtureTree}

// boardVMIREvidencePaths are the exact BVM11d Warrant adopter inputs.
var boardVMIREvidencePaths = []string{
	"code/packages/rust/Cargo.lock",
	"code/specs/board-vm-ir.warrant",
	"code/packages/rust/board-vm-ir/evidence.bindings",
	"code/specs/fixtures/board-vm-ir-v1/call-u8.tfv",
	"code/specs/fixtures/board-vm-ir-v1/call-u16.tfv",
	"code/specs/fixtures/board-vm-ir-v1/generate.py",
	"code/specs/fixtures/board-vm-ir-v1/test_generate.py",
	"code/specs/fixtures/board-vm-ir-v1/README.md",
	"code/packages/rust/board-vm-ir/tests/generated/warrant_evidence.rs",
	"code/packages/rust/board-vm-ir/tests/generated/tables/call_u8.tfv",
	"code/packages/rust/board-vm-ir/tests/generated/tables/call_u16.tfv",
	"code/packages/rust/board-vm-ir/tests/warrant_evidence.rs",
	"code/packages/rust/board-vm-ir/evidence/test-manifest.json",
	"code/packages/rust/board-vm-ir/Cargo.toml",
	"code/packages/rust/board-vm-ir/BUILD",
	"code/packages/rust/board-vm-ir/BUILD_windows",
	"code/scripts/run_board_vm_ir_evidence.py",
	"code/scripts/test_run_board_vm_ir_evidence.py",
	"code/scripts/run_board_vm_crc_evidence.py",
	"code/scripts/check_board_vm_ir_mutant.py",
	"code/scripts/test_board_vm_ir_mutant.py",
	"code/scripts/check_board_vm_crc_mutant.py",
	"code/scripts/warrant_negctl.py",
	"code/scripts/tests/test_warrant_negctl.py",
	"code/packages/rust/warrant-grammar/Cargo.toml",
	"code/packages/rust/warrant-grammar/src",
	"code/packages/rust/ct-compare/Cargo.toml",
	"code/packages/rust/ct-compare/src",
	"code/packages/rust/sha256/Cargo.toml",
	"code/packages/rust/sha256/src",
	"code/packages/rust/test-bootstrap/Cargo.toml",
	"code/packages/rust/test-bootstrap/src",
	"code/packages/rust/zeroize/Cargo.toml",
	"code/packages/rust/zeroize/src",
	"code/packages/rust/directed-graph/Cargo.toml",
	"code/packages/rust/directed-graph/src",
	"code/packages/rust/grammar-tools/Cargo.toml",
	"code/packages/rust/grammar-tools/src",
	"code/packages/rust/graph/Cargo.toml",
	"code/packages/rust/graph/src",
	"code/packages/rust/lexer/Cargo.toml",
	"code/packages/rust/lexer/src",
	"code/packages/rust/parser/Cargo.toml",
	"code/packages/rust/parser/src",
	"code/packages/rust/state-machine/Cargo.toml",
	"code/packages/rust/state-machine/src",
	"code/grammars/warrant",
}

var boardVMIREvidenceTreePaths = append(append([]string{}, boardVMIRGeneratorTreePaths...), "code/grammars/warrant")

var boardVMIRGeneratorTreePaths = []string{
	"code/packages/rust/warrant-grammar/src",
	"code/packages/rust/ct-compare/src",
	"code/packages/rust/sha256/src",
	"code/packages/rust/test-bootstrap/src",
	"code/packages/rust/zeroize/src",
	"code/packages/rust/directed-graph/src",
	"code/packages/rust/grammar-tools/src",
	"code/packages/rust/graph/src",
	"code/packages/rust/lexer/src",
	"code/packages/rust/parser/src",
	"code/packages/rust/state-machine/src",
}

// boardVMProtocolEvidencePaths are the exact BVM09 and BVM11 files consumed
// by the Rust protocol package's corpus and CRC evidence checks.
var boardVMProtocolEvidencePaths = []string{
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

const (
	tlsP256FieldSquareInverseCasesPath  = "code/specs/data/tls-p256-field-square-inverse/cases.json"
	tlsP256FieldSquareInverseOraclePath = "code/specs/data/tls-p256-field-square-inverse/oracle.py"
)

var repositoryInputConsumers = []repositoryInputConsumer{
	// NETSIM-001: the Python deterministic-link tests read these exact shared
	// schema and conformance vectors. Keep selection and fallback cache inputs
	// registered together so fixture-only edits cannot reuse stale results.
	{
		name: "python/network-stack", language: "python",
		inputs:  "the deterministic network simulation schema and vectors",
		matches: isNetworkSimulationFixture,
		paths:   networkSimulationFixturePaths,
	},
	{
		name:     "unknown/products",
		language: "unknown",
		inputs:   "the docs sources, statistics, manifests and CLI spec files its render stage reads",
		matches:  isProductsDocsInput,
		paths:    productsDocsPaths,
		globs:    productsDocsGlobs,
	},
	{
		name:     "go/programs/microbenchmark-experiments",
		language: "go",
		inputs:   "the predeclared traversal and growth experiment plans",
		matches:  isMicrobenchmarkExperimentPlan,
		paths:    microbenchmarkExperimentPlanPaths,
	},
	// BVM11d binds the IR evidence and the locked Warrant generator dependency tree.
	{
		name: "rust/board-vm-ir", language: "rust",
		inputs:    "the BVM11d evidence and the locked Warrant generator plus its local Cargo source dependency tree",
		matches:   isBoardVMIREvidenceInput,
		paths:     boardVMIREvidencePaths,
		treePaths: boardVMIREvidenceTreePaths,
	},
	// BVM09/BVM11: the protocol corpus and CRC evidence checks consume these
	// exact Warrant, fixture, generated evidence, and helper files.
	{
		name: "rust/board-vm-protocol", language: "rust",
		inputs:    "the BVM01 protocol vectors/reference and BVM11 Warrant, CRC, fresh-output and mutation evidence inputs",
		matches:   isBoardVMProtocolCorpusInput,
		paths:     boardVMProtocolEvidencePaths,
		treePaths: boardVMProtocolEvidenceTreePaths,
	},
	{
		name:     "csharp/board-vm-protocol",
		language: "csharp",
		inputs:   "the BVM01/BVM09/BVM13 authority, live fixture/oracle, and shared C# TAP test-bootstrap source",
		matches:  isCSharpBoardVMProtocolInput,
		paths:    csharpBoardVMProtocolStaticInputPaths(),
		globs:    boardVMCSharpSourceGlobs,
	},
	{
		name: "rust/board-vm-bluetooth", language: "rust",
		inputs:  "the native macOS write-waiter mutation controller and shared bounded process supervisor",
		matches: isBoardVMBluetoothWriteControlInput,
		paths:   boardVMBluetoothWriteControlRoutePaths,
	},
	{
		name:     "java/board-vm-protocol",
		language: "java",
		inputs:   "the Java BVM01 codec contract, shared v1 corpus, and independent Python reference",
		matches:  isJavaBoardVMProtocolInput,
		paths:    javaBoardVMProtocolInputPaths,
	},
	{
		name: "typescript/board-vm-client", language: "typescript",
		inputs:  "the language-neutral BVM01 v1 vectors and independent Python reference",
		matches: isBoardVMProtocolVectorsInput,
		paths:   []string{boardVMProtocolVectorsPath, boardVMProtocolReferencePath},
	},
	{
		name: "rust/board-vm-client", language: "rust",
		inputs:  "the shared high-level response exchange cases",
		matches: isBoardVMResponseExchangeInput,
		paths:   []string{boardVMResponseExchangesPath},
	},
	{
		name: "typescript/board-vm-client", language: "typescript",
		inputs:  "the shared high-level response exchange cases",
		matches: isBoardVMResponseExchangeInput,
		paths:   []string{boardVMResponseExchangesPath},
	},
	{
		name: "rust/board-vm-device", language: "rust",
		inputs:  "the shared literal PING session cases compiled into Device endpoint tests",
		matches: isBoardVMPingSessionFixtureInput,
		paths:   []string{boardVMPingSessionFixturePath},
	},
	{
		name: "rust/board-vm-loopback", language: "rust",
		inputs:  "the shared literal PING session cases compiled into Loopback endpoint tests",
		matches: isBoardVMPingSessionFixtureInput,
		paths:   []string{boardVMPingSessionFixturePath},
	},
	{
		name: "typescript/board-vm-client", language: "typescript",
		inputs:  "the shared TypeScript base config, isolated source-mutation controller, and process-tree supervisor",
		matches: isBoardVMTypeScriptInputControl,
		paths:   []string{boardVMTypeScriptBaseConfigPath, boardVMTypeScriptInputControlsPath, boardVMTypeScriptInputSupervisorPath},
	},
	{
		name: "rust/board-vm-client", language: "rust",
		inputs:  "the isolated RESET client source-control runner, selector tests, metadata helper, metadata fixture and tests, shared process-tree supervisor, and canonical Rust Cargo config",
		matches: isBoardVMClientResetControlInput,
		paths: []string{
			boardVMClientResetControlsPath, boardVMClientResetControlsTestPath,
			boardVMClientResetMetadataHelperPath, boardVMClientResetMetadataTestPath, boardVMClientResetMetadataFixturePath,
			boardVMTypeScriptInputSupervisorPath, boardVMClientRustCargoConfigPath,
		},
	},
	// F02's public Python replay reads the canonical Rust-owned corpus and its
	// independent candidate oracle. Register both exact inputs for selection,
	// Kiln export, and the legacy package cache key.
	{
		name: "python/tls13-hkdf-label", language: "python",
		inputs:  "the canonical TLS HKDF label corpus and independent Python oracle",
		matches: isTls13HkdfLabelInput,
		paths:   []string{tls13HkdfLabelCasesPath, tls13HkdfLabelOraclePath},
	},
	// F03c and F03e3's Rust candidate replays the independent add/sub and
	// multiplication corpora through the same public limb package.
	{
		name: "rust/tls-limb-arithmetic", language: "rust",
		inputs:  "the pinned TLS limb arithmetic and multiplication cases and independent Python oracles",
		matches: isTlsLimbArithmeticInput,
		paths:   []string{tlsLimbArithmeticCasesPath, tlsLimbArithmeticOraclePath, tlsLimbMultiplyCasesPath, tlsLimbMultiplyOraclePath},
	},
	// F04c/F04f/F04i's separate Rust field package replays the independent field corpora.
	{
		name: "rust/tls-p256-field", language: "rust",
		inputs:  "the pinned P-256 add/subtract, multiply, square, and inverse cases and independent Python oracles",
		matches: isTlsP256FieldInput,
		paths:   []string{tlsP256FieldCasesPath, tlsP256FieldOraclePath, tlsP256FieldMulCasesPath, tlsP256FieldMulOraclePath, tlsP256FieldSquareInverseCasesPath, tlsP256FieldSquareInverseOraclePath},
	},
	// HOS-07b: the staged Rust adapter consumes only the canonical instruction
	// input. Its independent architectural oracle is local to the Rust test.
	{
		name: "rust/riscv-simulator", language: "rust",
		inputs:  "the canonical D05 RV32I input program",
		matches: isRustRiscvD05Input,
		paths:   []string{goRiscvD05FixtureInputPath},
	},
	// HOS-D06-RUST: the native Core test reads only the D-MEM program input
	// and its architectural oracle; the Go cycle trace and verifier are not
	// Rust inputs.
	{
		name: "rust/riscv-simulator", language: "rust",
		inputs:  "the D-MEM input program and independent architectural oracle",
		matches: isRustRiscvDmemReadyInput,
		paths:   rustRiscvDmemReadyPaths,
	},
	// HOS-D07-RUST: the native Rust topology test reads the shared input;
	// its architectural result remains independently checked in that test.
	{
		name: "rust/riscv-simulator", language: "rust",
		inputs:  "the canonical RV32I pipeline-topology input",
		matches: isRustRiscvD07TopologyInput,
		paths:   []string{goRiscvTopologyInputPath},
	},
	// HOS-D05-GO4: the Go RISC-V package BUILD replays this exact external
	// input, captured trace, and public-API adapter. Keep predicate and hash
	// inputs limited to the three files the adapter reads or is run from.
	{
		name: "go/riscv-simulator", language: "go",
		inputs:  "the captured Go RV32I pipeline input, trace, and external replay adapter",
		matches: isGoRiscvD05FixtureInput,
		paths:   goRiscvD05FixturePaths,
	},
	// HOS-D06-GO4: the D-MEM adapter verifies its own input, oracle, trace, and
	// adapter. Its referenced D05 input and trace remain covered by the existing
	// D05 row, so the package cache is the exact union of both rows.
	{
		name: "go/riscv-simulator", language: "go",
		inputs:  "the Go D-MEM input, oracle, trace, and external replay adapter",
		matches: isGoRiscvDmemReadyFixtureInput,
		paths:   goRiscvDmemReadyFixturePaths,
	},
	// D07: the Go topology adapter reads only the canonical input; the package
	// BUILD invokes this fixture-side adapter directly from its package root.
	{
		name: "go/riscv-simulator", language: "go",
		inputs:  "the canonical RV32I topology input and Go fixture adapter",
		matches: isGoRiscvTopologyFixtureInput,
		paths:   goRiscvTopologyFixturePaths,
	},
	// HOS-D08-GO: replay the branch-depth input through the Go native Core.
	// Keep the cache and selector limited to the fixture and its adapter.
	{
		name: "go/riscv-simulator", language: "go",
		inputs:  "the canonical RV32I branch-depth input and Go replay adapter",
		matches: isGoRV32IBranchDepthInput,
		paths:   rv32iBranchDepthGoPaths,
	},
	// HOS03d: the native Go semantic simulator replays both canonical OS
	// profiles through its external fixture verifier.
	{
		name: "go/os-architecture-simulator", language: "go",
		inputs:  "the canonical OS architecture profiles and Go conformance verifier",
		matches: isGoOSArchitectureFixtureInput,
		paths:   []string{osArchitectureProfilesPath, osArchitectureGoConformancePath},
	},
	// HOS03f: the Go profile package also replays the separate virtual-I/O
	// histories. Keep its exact case corpus and external adapter as a distinct
	// row so changes do not select unrelated profiles or language ports.
	{
		name: "go/os-architecture-simulator", language: "go",
		inputs:  "the canonical virtual-I/O histories and Go external replay adapter",
		matches: isGoVirtualIOFixtureInput,
		paths:   []string{virtualIOFixturePath, virtualIOGoReplayPath},
	},
	// HOS05: the native Go GM-NAA profile replays its exact source-grounded
	// teaching trace through the fixture-side adapter. The schema and HOS05
	// prose are not runtime inputs.
	{
		name: "go/gmnaa-io-batch-monitor", language: "go",
		inputs:  "the canonical GM-NAA batch history and external Go replay adapter",
		matches: isGoGMNAABatchMonitorFixtureInput,
		paths:   []string{gmnaaBatchFixturePath, gmnaaGoReplayPath},
	},
	// HOS03e: the Python semantic simulator replays the same profiles through
	// its external verifier. Keep its adapter hash and selector exact.
	{
		name:     "python/os-architecture-simulator",
		language: "python",
		inputs:   "the canonical OS architecture profiles and Python external verifier",
		matches:  isPythonOSArchitectureFixtureInput,
		paths:    []string{osArchitectureProfilesPath, osArchitecturePythonVerifyPath},
	},
	// HOS03f: standalone Python virtual-I/O reducers replay the canonical cases
	// through their adapter; HOS03 remains a build-only prerequisite.
	{
		name:     "python/virtual-io-profiles",
		language: "python",
		inputs:   "the canonical virtual-I/O histories and Python external replay adapter",
		matches:  isPythonVirtualIOFixtureInput,
		paths:    []string{virtualIOFixturePath, virtualIOPythonReplayPath},
	},
	// HOS04b: the native Python OFD package replays canonical descriptors
	// through its fixture-side adapter.
	{
		name:     "python/open-file-description",
		language: "python",
		inputs:   "the canonical open-file-description histories and Python replay adapter",
		matches:  isPythonOpenFileDescriptionFixtureInput,
		paths:    openFileDescriptionPythonPaths,
	},
	// HOS04a: the native Python process-table package replays the canonical
	// process records through its fixture-side adapter.
	{
		name:     "python/process-table",
		language: "python",
		inputs:   "the canonical process-table histories and Python fixture adapter",
		matches:  isPythonProcessTableFixtureInput,
		paths:    []string{processTableFixturePath, processTablePythonReplayPath},
	},
	// HOS04d: the native Python virtual deadline queue replays only the shared
	// timer vectors and its fixture-side adapter. The spec and README are not
	// runtime inputs and do not broaden this selector.
	{
		name:     "python/virtual-deadline-queue",
		language: "python",
		inputs:   "the canonical virtual deadline vectors and Python fixture adapter",
		matches:  isPythonVirtualDeadlineQueueFixtureInput,
		paths:    []string{virtualDeadlineFixturePath, virtualDeadlinePythonReplayPath},
	},
	// HOS04e: the detached sleeper profile and build-only HOS03 Machine adapter
	// read the canonical sleeper vectors; neither reads the prose or schema.
	{
		name:     "python/sleeper-wakeup-profile",
		language: "python",
		inputs:   "the canonical sleeper histories and both Python fixture adapters",
		matches:  isPythonSleeperWakeupFixtureInput,
		paths: []string{
			sleeperWakeupFixturePath,
			sleeperWakeupPythonReplayPath,
			sleeperWakeupPythonMachinePath,
		},
	},
	// HOS-ARCH-b/c: the architecture package BUILD validates canonical
	// architecture profiles, machine-board fixtures, and the RV32I board
	// fixture, plus their exact verifier scripts. Keep selection and cache
	// inputs in lockstep.
	{
		name: "typescript/os-architecture-simulator", language: "typescript",
		inputs:  "the canonical OS architecture, machine-board, and RV32I fixtures and their BUILD verifiers",
		matches: isOSArchitectureFixtureInput,
		paths: []string{
			osArchitectureProfilesPath, osArchitectureVerifyPath,
			osMachineBoardsPath, osMachineVerifyPath,
			osMachineRiscvPath, osMachineRiscvVerifyPath,
		},
	},
	// HOS07b/D07: the reusable TypeScript adapter reads only the canonical
	// D05/D07 inputs and their external verifiers. Go expected traces are not inputs.
	{
		name: "typescript/riscv-core-adapter", language: "typescript",
		inputs:  "the canonical D05 and D07 inputs and external TypeScript verifiers",
		matches: isTypeScriptRiscvAdapterInput,
		paths: []string{
			riscvD05InputPath, riscvD05TypeScriptAdapterPath,
			goRiscvTopologyInputPath, rv32iTopologyTypeScriptAdapterPath,
		},
	},
	// HOS07b's workbench consumes the canonical D05, D07, and HOS03 profile
	// inputs, plus its fixture-adjacent D05 staged-adapter verifier.
	{
		name: "typescript/programs/unix-history-simulator", language: "typescript",
		inputs:  "the canonical D05, D07, and HOS03 profile inputs and external D05 staged-adapter verifier",
		matches: isTypeScriptRiscvWorkbenchInput,
		paths:   []string{riscvD05InputPath, goRiscvTopologyInputPath, osArchitectureProfilesPath, riscvD05TypeScriptAdapterPath},
	},
	// HOS-002b: each reusable port replays the canonical shared trace. The
	// helper/build drivers and external adapters are narrower inputs read only
	// by the package recipes that compile those adapters.
	historicalUnixFixtureRow("c"),
	historicalUnixFixtureRow("cpp"),
	historicalUnixFixtureRow("csharp"),
	historicalUnixFixtureRow("dart"),
	historicalUnixFixturePackageRow("elixir/unix_history_simulator", "elixir"),
	historicalUnixFixtureRow("fsharp"),
	historicalUnixFixtureRow("go"),
	historicalUnixFixtureRow("java"),
	historicalUnixFixtureRow("haskell"),
	historicalUnixFixtureRow("kotlin"),
	historicalUnixFixtureRow("lua"),
	historicalUnixFixtureRow("ocaml"),
	historicalUnixFixtureRow("perl"),
	historicalUnixFixtureRow("python"),
	historicalUnixFixturePackageRow("ruby/unix_history_simulator", "ruby"),
	historicalUnixFixtureRow("rust"),
	historicalUnixFixtureRow("swift"),
	historicalUnixFixtureRow("typescript"),
	historicalUnixFixtureRow("wasm"),
	{
		name:      "wasm/unix-history-simulator",
		language:  "wasm",
		inputs:    "the locked fixture-side WAT compiler and its local Rust parser/encoder sources",
		matches:   isHistoricalUnixWasmCompilerInput,
		paths:     append(append([]string{}, historicalUnixWasmCompilerFiles...), historicalUnixWasmCompilerTrees...),
		treePaths: historicalUnixWasmCompilerTrees,
	},
	{
		name:     "python/historical-web",
		language: "python",
		inputs:   "the shared HWEB-00, HTML 2.0 paragraph, list, document-shell, and decimal-reference vectors, plus HTTP/1.0 request-line, status-line, header-field, header-block, response-head, Content-Length, and request-head vectors",
		matches:  isHistoricalWebPythonInput,
		paths:    historicalWebPythonInputPaths,
	},
	{
		name:     "go/historical-web",
		language: "go",
		inputs:   "the shared HWEB-00, HTML 2.0 paragraph, list, and document-shell vectors, plus HTTP/1.0 request-line, status-line, header-field, header-block, response-head, and Content-Length vectors",
		matches:  isHistoricalWebGoInput,
		paths:    historicalWebGoInputPaths,
	},
	{
		name:     "rust/historical-web",
		language: "rust",
		inputs:   "the shared HWEB-00 and HWEB-06 historical web vectors",
		matches:  isHistoricalWebRustInput,
		paths:    historicalWebRustInputPaths,
	},
	{
		name:     "rust/historical-web-twig",
		language: "rust",
		inputs:   "the Twig HWEB-00 HTTP/0.9 source and shared historical web vectors",
		matches:  isHistoricalWebTwigHTTP09Input,
		paths:    []string{historicalWebTwigHTTP09SourcePath, historicalWebVectorsPath},
	},
	{
		name:     "typescript/historical-web",
		language: "typescript",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "ruby/historical_web",
		language: "ruby",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "c/historical-web",
		language: "c",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "cpp/historical-web",
		language: "cpp",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "csharp/historical-web",
		language: "csharp",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "fsharp/historical-web",
		language: "fsharp",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "java/historical-web",
		language: "java",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "kotlin/historical-web",
		language: "kotlin",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "perl/historical-web",
		language: "perl",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "lua/historical_web",
		language: "lua",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "elixir/historical_web",
		language: "elixir",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "haskell/historical-web",
		language: "haskell",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "ocaml/historical-web",
		language: "ocaml",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "dart/historical-web",
		language: "dart",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "swift/historical-web",
		language: "swift",
		inputs:   "the shared HWEB-00 historical web vectors",
		matches:  isHistoricalWebVectors,
		paths:    []string{historicalWebVectorsPath},
	},
	{
		name:     "dart/pbt",
		language: "dart",
		inputs:   "the JSON pbt-v1 property-engine cases read by Dart tests",
		matches:  isDartPbtV1Cases,
		paths:    []string{dartPbtV1CasesPath},
	},
	{
		name:     "dart/fuzz",
		language: "dart",
		inputs:   "the JSON fuzz-v1 fuzz-engine cases read by Dart tests",
		matches:  isDartFuzzV1Cases,
		paths:    []string{dartFuzzV1CasesPath},
	},
	historicalUnixAdapterRow("c", historicalUnixCAdapterPath),
	historicalUnixAdapterRow("cpp", historicalUnixCppAdapterPath),
	historicalUnixAdapterRow("java", historicalUnixJavaAdapterPath),
	historicalUnixAdapterRow("lua", historicalUnixLuaAdapterPath),
	historicalUnixAdapterRow("csharp", historicalUnixCsharpAdapterPath),
	historicalUnixAdapterRow("csharp", historicalUnixCsharpProjectPath),
	historicalUnixAdapterRow("fsharp", historicalUnixFsharpAdapterPath),
	historicalUnixAdapterRow("fsharp", historicalUnixFsharpProjectPath),
	historicalUnixAdapterRow("dart", historicalUnixDartAdapterPath),
	historicalUnixAdapterRow("kotlin", historicalUnixKotlinAdapterPath),
	historicalUnixAdapterPackageRow("elixir/unix_history_simulator", "elixir", historicalUnixElixirAdapterPath),
	historicalUnixElixirDriverRow(),
	historicalUnixAdapterRow("haskell", historicalUnixHaskellCabalPath),
	historicalUnixAdapterRow("haskell", historicalUnixHaskellMainPath),
	historicalUnixAdapterRow("wasm", historicalUnixWasmAdapterPath),
	historicalUnixAdapterRow("wasm", historicalUnixWasmComponentPath),
	historicalUnixReplayRow("c"),
	historicalUnixReplayRow("cpp"),
	historicalUnixReplayRow("java"),
	historicalUnixReplayRow("lua"),
	historicalUnixReplayRow("csharp"),
	historicalUnixReplayRow("fsharp"),
	historicalUnixReplayRow("dart"),
	historicalUnixReplayPackageRow("elixir/unix_history_simulator", "elixir"),
	historicalUnixReplayRow("haskell"),
	historicalUnixReplayRow("ocaml"),
	historicalUnixReplayRow("swift"),
	historicalUnixReplayRow("wasm"),
	historicalUnixBuildNativeRow("c"),
	historicalUnixBuildNativeRow("cpp"),
	historicalUnixBuildNativeRow("java"),
	historicalUnixBuildNativeRow("lua"),
	historicalUnixBuildDotnetRow("csharp"),
	historicalUnixBuildDotnetRow("fsharp"),
	historicalUnixAdapterRow("ocaml", historicalUnixOcamlAdapterPath),
	historicalUnixAdapterRow("swift", historicalUnixSwiftPackagePath),
	historicalUnixAdapterRow("swift", historicalUnixSwiftMainPath),
	historicalUnixBuildOcamlSwiftRow("ocaml"),
	historicalUnixBuildOcamlSwiftRow("swift"),
	{
		name:     "rust/twig-guest-microbenchmark",
		language: "rust",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	// The WASM package BUILD runs the independent Node consumer after producing
	// the artifact. Keep the exact script in both selection and hash inputs; the
	// test directory is not a separately discovered package root.
	{
		name:     "wasm/microbenchmark",
		language: "wasm",
		inputs:   "the external Node consumer that loads and exercises the emitted WASM artifact",
		matches:  isWasmMicrobenchmarkConsumer,
		paths:    []string{wasmMicrobenchmarkConsumerPath},
	},
	{
		name:     "rust/wasm-guest-microbenchmark",
		language: "rust",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "go/programs/benchmark-tool",
		language: "go",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "csharp/microbenchmark",
		language: "csharp",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "csharp/rank-statistics",
		language: "csharp",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "fsharp/microbenchmark",
		language: "fsharp",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "fsharp/rank-statistics",
		language: "fsharp",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "java/microbenchmark",
		language: "java",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "java/rank-statistics",
		language: "java",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "kotlin/microbenchmark",
		language: "kotlin",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "kotlin/rank-statistics",
		language: "kotlin",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "c/microbenchmark",
		language: "c",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "c/rank-statistics",
		language: "c",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "swift/microbenchmark",
		language: "swift",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "swift/rank-statistics",
		language: "swift",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "cpp/microbenchmark",
		language: "cpp",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "cpp/rank-statistics",
		language: "cpp",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "ruby/microbenchmark",
		language: "ruby",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "ruby/rank_statistics",
		language: "ruby",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "rust/microbenchmark",
		language: "rust",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "rust/rank-statistics",
		language: "rust",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "typescript/microbenchmark",
		language: "typescript",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "typescript/rank-statistics",
		language: "typescript",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "go/microbenchmark",
		language: "go",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "go/rank-statistics",
		language: "go",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "python/microbenchmark",
		language: "python",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "python/rank-statistics",
		language: "python",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "dart/microbenchmark",
		language: "dart",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "dart/rank-statistics",
		language: "dart",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "elixir/microbenchmark",
		language: "elixir",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "elixir/rank_statistics",
		language: "elixir",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "lua/microbenchmark",
		language: "lua",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "lua/rank_statistics",
		language: "lua",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "perl/microbenchmark",
		language: "perl",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "perl/rank-statistics",
		language: "perl",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "haskell/microbenchmark",
		language: "haskell",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "haskell/rank-statistics",
		language: "haskell",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "ocaml/microbenchmark",
		language: "ocaml",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "ocaml/rank-statistics",
		language: "ocaml",
		inputs:   "the shared paired microbenchmark results fixture",
		matches:  isMicrobenchmarkPairsFixture,
		paths:    []string{microbenchmarkPairsFixturePath},
	},
	{
		name:     "dart/hash-map",
		language: "dart",
		inputs:   "the shared DT18 hash-map contract and v1 fixture",
		matches:  isDt18HashMapInput,
		paths:    dt18HashMapPaths,
	},
	{
		name:     "swift/hash-map",
		language: "swift",
		inputs:   "the shared DT18 hash-map contract and v1 fixture",
		matches:  isDt18HashMapInput,
		paths:    dt18HashMapPaths,
	},
	{
		name:     "rust/hash-functions",
		language: "rust",
		inputs:   "the shared DT17 byte-hash and Dart profile contract plus v1 fixture",
		matches:  isDt17HashFunctionsInput,
		paths:    dt17HashFunctionsPaths,
	},
	{
		name:     "dart/hash-functions",
		language: "dart",
		inputs:   "the shared DT17 byte-hash and Dart profile contract plus v1 fixture",
		matches:  isDt17HashFunctionsInput,
		paths:    dt17HashFunctionsPaths,
	},
	{
		name:     "dart/fenwick-tree",
		language: "dart",
		inputs:   "the shared DT06 Fenwick contract and v1 conformance fixture",
		matches:  isFenwickTreeContractInput,
		paths:    fenwickTreeContractPaths,
	},
	{
		name:     "python/fenwick-tree",
		language: "python",
		inputs:   "the shared DT06 Fenwick contract and v1 conformance fixture",
		matches:  isFenwickTreeContractInput,
		paths:    fenwickTreeContractPaths,
	},
	{
		name:     "python/dsp-filters",
		language: "python",
		inputs:   "the shared Biquad/SOS conformance fixture read by package tests",
		matches:  isBiquadSosFixture,
		paths:    biquadSosFixturePaths,
	},
	{
		name:     "rust/dsp-filters",
		language: "rust",
		inputs:   "the shared Biquad/SOS conformance fixture read by package tests",
		matches:  isBiquadSosFixture,
		paths:    biquadSosFixturePaths,
	},
	{
		name:     "typescript/dsp-filters",
		language: "typescript",
		inputs:   "the shared Biquad/SOS conformance fixture read by package tests",
		matches:  isBiquadSosFixture,
		paths:    biquadSosFixturePaths,
	},
	{
		name:     "rust/vos-manifest",
		language: "rust",
		inputs:   "the vos_contract and vos_document grammar pairs it embeds",
		matches:  isVosGrammarInput,
		paths:    vosGrammarPaths,
	},
	{
		name:     "rust/pif-grammar",
		language: "rust",
		inputs:   "the pif.tokens and pif.grammar pair it embeds and the VER32 section 4.6 worked example its fixture is checked against",
		matches:  isPifGrammarInput,
		paths:    pifGrammarPaths,
	},
	{
		name:     "rust/adl-prelude",
		language: "rust",
		inputs:   "the committed PIF prelude and ordered ADL core, Nat, Int, additive, multiplicative, and order files read by the kernel and printer tests",
		matches:  isAdlPreludePifInput,
		paths:    adlPreludePifPaths,
	},
	{
		name:     "rust/programs/vos-link",
		language: "rust",
		inputs:   "the vos_contract and vos_document grammar pairs vos-manifest embeds, and the Cargo.toml and vos.toml of every vos-* crate, which its BUILD sweeps outside Cargo (check-publish, VOS-D104), the hardware-profile refusal document its lane test embeds, and the specifications and Warrant documents its tests read",
		matches: func(changed string) bool {
			return isVosGrammarInput(changed) || isVosPublishInput(changed) || isVosHardwareRefusalInput(changed) ||
				slices.Contains(vosLinkSpecReadPaths, changed)
		},
		paths: slices.Concat(vosGrammarPaths, vosHardwareRefusalPaths, vosLinkSpecReadPaths),
		globs: vosPublishGlobs,
	},
	// PIF-INPUT-001: pif-prelude's generator test embeds the committed output;
	// it is not a Cargo dependency edge and must be selected directly on edits.
	{
		name:     "rust/pif-prelude",
		language: "rust",
		inputs:   "the committed PIF prelude that the generator drift test embeds",
		matches:  isPifPreludeInput,
		paths:    pifPreludePifPaths,
	},
	vosImplementationRow("vos-sched-fp-bitmap"),
	vosImplementationRow("vos-pool-any"),
	vosImplementationRow("vos-pool-bitmap"),
	vosImplementationRow("vos-sched-any"),
	vosImplementationRow("vos-sched-rr"),
	vosImplementationRow("vos-probe-ready"),
	// CV2-F13: the non-VOS Rust crates whose BUILD runs `gen_evidence -- --check <crate>`.
	// TestWarrantEvidenceRowsCoverEveryEvidenceCrate pins this list to the checkout.
	warrantEvidenceRow("adj-lang"),
	warrantEvidenceRow("adjudication-audit-trail"),
	warrantEvidenceRow("adjudication-ir"),
	warrantEvidenceRow("arithmetic"),
	warrantEvidenceRow("audio-device-sink"),
	warrantEvidenceRow("audio-edit-core"),
	warrantEvidenceRow("ct-compare"),
	warrantEvidenceRow("daw-timeline"),
	warrantEvidenceRow("gf256"),
	warrantEvidenceRow("hash-functions"),
	warrantEvidenceRow("indian-music-theory"),
	warrantEvidenceRow("logic-engine"),
	warrantEvidenceRow("logic-gates"),
	warrantEvidenceRow("logic-core"),
	logicGatesBasicRow(),
	warrantEvidenceRow("lzw"),
	warrantEvidenceRow("midi-core"),
	warrantEvidenceRow("note-frequency"),
	warrantEvidenceRow("pcm-audio"),
	warrantEvidenceRow("sha1"),
	warrantEvidenceRow("sha256"),
	warrantEvidenceRow("wasm-leb128"),
	warrantEvidenceRow("x25519"),
	warrantEvidenceRow("zeroize"),
	{
		// The coverage test above reads every crate's evidence.bindings and BUILD files, so a
		// PR that adds an adopter (and with it an evidence.bindings) must run the build tool's
		// tests; otherwise the missing row is found in some later unrelated PR.  BUILD edits
		// are deliberately not a trigger: any Rust BUILD edit would select the build tool.
		name:     "go/programs/build-tool",
		language: "go",
		inputs:   "the evidence.bindings of every Rust crate, which TestWarrantEvidenceRowsCoverEveryEvidenceCrate reads (CV2-F13)",
		matches:  isRustEvidenceBindings,
		globs:    []string{rustEvidenceBindingsGlob},
	},
	vosContractRow("vos-sched-contract"),
	vosContractRow("vos-pool-contract"),
	vosContractRow("vos-thread-contract"),
	{
		name:     "rust/programs/vos-capacity-probe",
		language: "rust",
		inputs:   "the committed results file code/specs/data/vos30-capacity-results.json, the VOS30 spec and the two Warrant documents its E1 rows digest, which its BUILD checks outside Cargo (check, table --check)",
		matches:  isVosCapacityProbeInput,
		paths:    vosCapacityProbePaths,
	},
	{
		name:     "rust/vos-shape-check",
		language: "rust",
		inputs:   "the Rust 2021 and 2024 lexical token grammars it embeds",
		matches:  isVosShapeGrammarInput,
		paths:    vosShapeGrammarPaths,
	},
	{
		name: "perl/conduit", language: "perl",
		inputs:  "the native Perl build helper and shared Rust XS bridge",
		matches: isNativePerlBuildInput,
		paths:   nativePerlBuildPaths,
	},
	{
		name: "perl/irc-server-native", language: "perl",
		inputs:  "the native Perl build helper and shared Rust XS bridge",
		matches: isNativePerlBuildInput,
		paths:   nativePerlBuildPaths,
	},
	{
		name: "perl/programs/conduit-hello", language: "perl",
		inputs:  "the native Perl build helper and shared Rust XS bridge",
		matches: isNativePerlBuildInput,
		paths:   nativePerlBuildPaths,
	},
	{
		name: "perl/gf256_native", language: "perl",
		inputs:  "the native Perl build helper and shared Rust XS bridge",
		matches: isNativePerlBuildInput,
		paths:   nativePerlBuildPaths,
	},
	{
		name: "perl/polynomial_native", language: "perl",
		inputs:  "the native Perl build helper and shared Rust XS bridge",
		matches: isNativePerlBuildInput,
		paths:   nativePerlBuildPaths,
	},
	{
		name: "perl/paint_codec_png_native", language: "perl",
		inputs:  "the native Perl build helper and shared Rust XS bridge",
		matches: isNativePerlBuildInput,
		paths:   nativePerlBuildPaths,
	},
	{
		name:     "rust/ct-compare",
		language: "rust",
		inputs:   "the CT01 corpus, L0 transport and independent projection",
		matches:  isCtCompareInput,
		paths:    ctCompareInputPaths,
	},
	{
		name:     "rust/ingot8-isa-table-check",
		language: "rust",
		inputs:   "the Ingot-8 isa-table data and its step-model contract (embedded with include_str!)",
		matches:  isIngot8IsaTableInput,
		paths:    ingot8IsaTableInputPaths,
	},
	{
		name:     "dart/ct-compare",
		language: "dart",
		inputs:   "the CT01 corpus",
		matches:  isCtCompareCorpus,
		paths:    ctCompareCorpusPaths,
	},
	{
		name:     "haskell/ct-compare",
		language: "haskell",
		inputs:   "the CT01 corpus",
		matches:  isCtCompareCorpus,
		paths:    ctCompareCorpusPaths,
	},
	{
		name:     "lua/ct-compare",
		language: "lua",
		inputs:   "the CT01 corpus",
		matches:  isCtCompareCorpus,
		paths:    ctCompareCorpusPaths,
	},
	{
		name:     "ocaml/ct-compare",
		language: "ocaml",
		inputs:   "the CT01 corpus",
		matches:  isCtCompareCorpus,
		paths:    ctCompareCorpusPaths,
	},
	{
		name:     "perl/ct-compare",
		language: "perl",
		inputs:   "the CT01 corpus",
		matches:  isCtCompareCorpus,
		paths:    ctCompareCorpusPaths,
	},
	{
		name:     "swift/ct-compare",
		language: "swift",
		inputs:   "the CT01 corpus",
		matches:  isCtCompareCorpus,
		paths:    ctCompareCorpusPaths,
	},
	{
		name:     "rust/mosaic-package-resolver",
		language: "rust",
		inputs:   "Mosaic manifests and sources under code/",
		matches:  isMosaicRepositorySource,
		globs:    mosaicRepositoryGlobs,
	},
	{
		name:     "python/rng",
		language: "python",
		inputs:   "the shared rng conformance corpus and the independent validator its BUILD runs",
		matches:  isRngInput,
		paths:    rngInputPaths,
	},
	{
		name:     "rust/fixed-point",
		language: "rust",
		inputs:   "the GBL-020a1 Warrant model, v1 corpus, and exact Cargo workspace/build configuration",
		matches:  isFixedPointInput,
		paths:    fixedPointInputPaths,
	},
	{
		name:     "rust/game-clock",
		language: "rust",
		inputs:   "the GAME10 Warrant model, v1 corpus, and exact Cargo workspace/build configuration",
		matches:  isGameClockInput,
		paths:    gameClockInputPaths,
	},
	{
		name:     "typescript/game-clock",
		language: "typescript",
		inputs:   "the shared GAME10 fixed-step clock v1 corpus",
		matches:  isGameClockCorpusInput,
		paths:    typescriptGameClockCorpusPaths,
	},
	{
		name:     "rust/game-input-frame",
		language: "rust",
		inputs:   "the GAME input action frame v1 corpus",
		matches:  isGameInputFrameV1,
		paths:    gameInputFrameV1Paths,
	},
	{
		name:     "typescript/game-input-frame",
		language: "typescript",
		inputs:   "the shared GAME input action frame v1 cases and exact TypeScript/Rust proof-tool configuration inputs",
		matches:  isTypeScriptGameInputFrameInput,
		paths:    typescriptGameInputFrameInputs,
	},
	{
		name:     "typescript/capability-ts-generator",
		language: "typescript",
		inputs:   "the exact D21 shared snapshot catalog/schema and nine registry fixture source/config/metadata inputs",
		matches:  isSnapshotCatalogInput,
		paths:    snapshotCatalogRepositoryInputs(),
	},
	{
		name:     "python/nand-flash",
		language: "python",
		inputs:   "the exact DB01 shared NAND flash vector",
		matches:  isNANDFlashFixture,
		paths:    nandFlashFixtureInputs,
	},
	{
		name:     "typescript/nand-flash",
		language: "typescript",
		inputs:   "the exact DB01 shared NAND flash vector",
		matches:  isNANDFlashFixture,
		paths:    nandFlashFixtureInputs,
	},
	{
		name:     "c/nand-flash",
		language: "c",
		inputs:   "the exact DB01 shared NAND flash vector",
		matches:  isNANDFlashFixture,
		paths:    nandFlashFixtureInputs,
	},
	{
		name:     "cpp/nand-flash",
		language: "cpp",
		inputs:   "the exact DB01 shared NAND flash vector",
		matches:  isNANDFlashFixture,
		paths:    nandFlashFixtureInputs,
	},
	{
		name:     "go/nand-flash",
		language: "go",
		inputs:   "the exact DB01 shared NAND flash vector",
		matches:  isNANDFlashFixture,
		paths:    nandFlashFixtureInputs,
	},
	{
		name:     "go/nand-page-program-cuts",
		language: "go",
		inputs:   "the exact DB04b shared NAND page-program cut vector",
		matches:  isNANDPageProgramCutsFixture,
		paths:    nandPageProgramCutsFixtureInputs,
	},
	{
		name:     "go/nand-block-erase-cuts",
		language: "go",
		inputs:   "the exact DB04d shared interrupted block-erase vector",
		matches:  isNANDBlockEraseCutsFixture,
		paths:    nandBlockEraseCutsFixtureInputs,
	},
	{
		name:     "python/hdd-simulator",
		language: "python",
		inputs:   "the exact DB02 shared HDD simulator vector",
		matches:  isHDDSimulatorFixture,
		paths:    hddSimulatorFixtureInputs,
	},
	{
		name:     "typescript/hdd-simulator",
		language: "typescript",
		inputs:   "the exact DB02 shared HDD simulator vector",
		matches:  isHDDSimulatorFixture,
		paths:    hddSimulatorFixtureInputs,
	},
	{
		name:     "c/hdd-simulator",
		language: "c",
		inputs:   "the exact DB02 shared HDD simulator vector",
		matches:  isHDDSimulatorFixture,
		paths:    hddSimulatorFixtureInputs,
	},
	{
		name:     "go/hdd-simulator",
		language: "go",
		inputs:   "the exact DB02 shared HDD simulator vector",
		matches:  isHDDSimulatorFixture,
		paths:    hddSimulatorFixtureInputs,
	},
	{
		name:     "go/hdd-write-crash-cuts",
		language: "go",
		inputs:   "the exact DB04a shared HDD write crash-cut vector",
		matches:  isHDDWriteCrashCutsFixture,
		paths:    hddWriteCrashCutsFixtureInputs,
	},
	{
		name:     "go/nand-read-fault-schedule",
		language: "go",
		inputs:   "the exact DB04c1 shared read-fault schedule vector",
		matches:  isNANDReadFaultScheduleFixture,
		paths:    nandReadFaultScheduleFixtureInputs,
	},
	{
		name:     "go/nand-factory-bad-blocks",
		language: "go",
		inputs:   "the exact DB04c2 factory bad-block vector",
		matches:  isNANDFactoryBadBlocksFixture,
		paths:    nandFactoryBadBlocksFixtureInputs,
	},
	{
		name:     "go/ftl-erase-budget",
		language: "go",
		inputs:   "the exact DB05d1 erase-budget vector",
		matches:  isFTLEraseBudgetFixture,
		paths:    ftlEraseBudgetFixtureInputs,
	},
	{
		name:     "go/ftl-allocation-retirement",
		language: "go",
		inputs:   "the exact DB05d2a retirement and DB04c2 factory bad-block vectors",
		matches:  isFTLAllocationRetirementFixture,
		paths:    ftlAllocationRetirementFixtureInputs,
	},
	{
		name:     "go/ftl-page-map",
		language: "go",
		inputs:   "the exact DB05a page-map and DB05c2a reclamation vectors",
		matches:  isFTLPageMapFixture,
		paths:    ftlPageMapFixtureInputs,
	},
	{
		name:     "go/ftl-erase-victim",
		language: "go",
		inputs:   "the exact DB05c1 and DB05c3c victim-selection vectors",
		matches:  isFTLEraseVictimFixture,
		paths:    ftlEraseVictimFixtureInputs,
	},
	{
		name:     "go/ftl-evacuation-plan",
		language: "go",
		inputs:   "the exact DB05c3a evacuation and DB05d2b1 retirement-drain vectors",
		matches:  isFTLEvacuationPlanFixture,
		paths:    ftlEvacuationPlanFixtureInputs,
	},
	{
		name:     "go/ftl-nand-relocation",
		language: "go",
		inputs:   "the four exact shared DB05 FTL relocation vectors",
		matches:  isFTLNANDRelocationFixture,
		paths:    ftlNANDRelocationFixtureInputs,
	},
	{
		name:     "python/trig",
		language: "python",
		inputs:   "the TRIG-REF-1 bit-exact corpus and the generator, oracle and validator its BUILD runs (--check)",
		matches:  isTrigReferenceInput,
		paths:    trigReferenceInputPaths,
	},
	{
		name:     "rust/trig",
		language: "rust",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "typescript/trig",
		language: "typescript",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "c/trig",
		language: "c",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "cpp/trig",
		language: "cpp",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "ruby/trig",
		language: "ruby",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "haskell/trig",
		language: "haskell",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "java/trig",
		language: "java",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "kotlin/trig",
		language: "kotlin",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "swift/trig",
		language: "swift",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "csharp/trig",
		language: "csharp",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "fsharp/trig",
		language: "fsharp",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "lua/trig",
		language: "lua",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "perl/trig",
		language: "perl",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "elixir/trig",
		language: "elixir",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "go/trig",
		language: "go",
		inputs:   "the shared TRIG-REF-1 bit-exact conformance corpus",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		// Dart's test reads the generated trig_reference_vectors.dart, not the TSVs;
		// python/trig's BUILD --check keeps that file in step with the corpus, and a
		// corpus change re-runs these tests against it.
		name:     "dart/trig",
		language: "dart",
		inputs:   "the shared TRIG-REF-1 corpus, via the generated Dart vector source",
		matches:  isTrigReferenceCorpus,
		paths:    trigReferenceCorpusPaths,
	},
	{
		name:     "rust/rng",
		language: "rust",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "rust/hamurabi",
		language: "rust",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "go/hamurabi",
		language: "go",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "python/hamurabi",
		language: "python",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "typescript/hamurabi",
		language: "typescript",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "rust/lunar-lander",
		language: "rust",
		inputs:   "the shared lunar lander conformance corpus",
		matches:  isLunarLanderCorpus,
		paths:    lunarLanderCorpusPaths,
	},
	{
		name:     "csharp/hamurabi",
		language: "csharp",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "fsharp/hamurabi",
		language: "fsharp",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "java/hamurabi",
		language: "java",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "kotlin/hamurabi",
		language: "kotlin",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "dart/hamurabi",
		language: "dart",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "swift/hamurabi",
		language: "swift",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "haskell/hamurabi",
		language: "haskell",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "c/hamurabi",
		language: "c",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "cpp/hamurabi",
		language: "cpp",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "ocaml/hamurabi",
		language: "ocaml",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "ruby/hamurabi",
		language: "ruby",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "elixir/hamurabi",
		language: "elixir",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "lua/hamurabi",
		language: "lua",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "perl/hamurabi",
		language: "perl",
		inputs:   "the shared hamurabi conformance corpus",
		matches:  isHamurabiCorpus,
		paths:    hamurabiCorpusPaths,
	},
	{
		name:     "go/lunar-lander",
		language: "go",
		inputs:   "the shared lunar lander conformance corpus",
		matches:  isLunarLanderCorpus,
		paths:    lunarLanderCorpusPaths,
	},
	{
		name:     "python/lunar-lander",
		language: "python",
		inputs:   "the shared lunar lander conformance corpus",
		matches:  isLunarLanderCorpus,
		paths:    lunarLanderCorpusPaths,
	},
	{
		name:     "typescript/lunar-lander",
		language: "typescript",
		inputs:   "the shared lunar lander conformance corpus",
		matches:  isLunarLanderCorpus,
		paths:    lunarLanderCorpusPaths,
	},
	{
		name:     "ruby/lunar-lander",
		language: "ruby",
		inputs:   "the shared lunar lander conformance corpus",
		matches:  isLunarLanderCorpus,
		paths:    lunarLanderCorpusPaths,
	},
	{
		name:     "elixir/lunar_lander",
		language: "elixir",
		inputs:   "the shared lunar lander conformance corpus",
		matches:  isLunarLanderCorpus,
		paths:    lunarLanderCorpusPaths,
	},
	{
		name:     "lua/lunar-lander",
		language: "lua",
		inputs:   "the shared lunar lander conformance corpus",
		matches:  isLunarLanderCorpus,
		paths:    lunarLanderCorpusPaths,
	},
	{
		name:     "perl/lunar-lander",
		language: "perl",
		inputs:   "the shared lunar lander conformance corpus",
		matches:  isLunarLanderCorpus,
		paths:    lunarLanderCorpusPaths,
	},
	{
		name:     "go/rng",
		language: "go",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "c/rng",
		language: "c",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "cpp/rng",
		language: "cpp",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "swift/rng",
		language: "swift",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "typescript/rng",
		language: "typescript",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "java/rng",
		language: "java",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "kotlin/rng",
		language: "kotlin",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "csharp/rng",
		language: "csharp",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "fsharp/rng",
		language: "fsharp",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "dart/rng",
		language: "dart",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "ruby/rng",
		language: "ruby",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "elixir/rng",
		language: "elixir",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "lua/rng",
		language: "lua",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "perl/rng",
		language: "perl",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "haskell/rng",
		language: "haskell",
		inputs:   "the shared rng conformance corpus",
		matches:  isRngCorpus,
		paths:    rngCorpusPaths,
	},
	{
		name:     "go/programs/kiln",
		language: "go",
		inputs:   "the toolchain pin sources its toolchains.json drift test reads",
		matches:  isKilnToolchainPinInput,
		paths:    kilnToolchainPinPaths,
	},
	{
		name:     "unknown/landing-page",
		language: "unknown",
		inputs:   "the generated portfolio-stats.json its evidence strip is rendered from",
		matches:  isLandingPortfolioStats,
		paths:    landingPortfolioStatsPaths,
	},
	{
		name:     "python/test-bootstrap",
		language: "python",
		inputs:   "the shared pbt-v1 property-engine conformance corpus and the independent validator its BUILD runs",
		matches:  isPbtInput,
		paths:    pbtInputPaths,
	},
	{
		name:     "python/test-bootstrap",
		language: "python",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "python/test-bootstrap",
		language: "python",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "go/test-bootstrap",
		language: "go",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "go/test-bootstrap",
		language: "go",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "java/test-bootstrap",
		language: "java",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "java/test-bootstrap",
		language: "java",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "java/test-bootstrap",
		language: "java",
		inputs:   "the Go fuzz engine's reference-vector table its differential test parses",
		matches:  isGoFuzzReferenceVectors,
		paths:    goFuzzReferenceVectorPaths,
	},
	{
		name:     "kotlin/test-bootstrap",
		language: "kotlin",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "fsharp/test-bootstrap",
		language: "fsharp",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "fsharp/test-bootstrap",
		language: "fsharp",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "c/test-bootstrap",
		language: "c",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "ocaml/test-bootstrap",
		language: "ocaml",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "cpp/test-bootstrap",
		language: "cpp",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "c/test-bootstrap",
		language: "c",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "c/test-bootstrap",
		language: "c",
		inputs:   "the Go fuzz engine's reference-vector table its differential test parses",
		matches:  isGoFuzzReferenceVectors,
		paths:    goFuzzReferenceVectorPaths,
	},
	{
		name:     "cpp/test-bootstrap",
		language: "cpp",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "cpp/test-bootstrap",
		language: "cpp",
		inputs:   "the Go fuzz engine's reference-vector table its differential test parses",
		matches:  isGoFuzzReferenceVectors,
		paths:    goFuzzReferenceVectorPaths,
	},
	{
		name:     "csharp/test-bootstrap",
		language: "csharp",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "ruby/test_bootstrap",
		language: "ruby",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "perl/test-bootstrap",
		language: "perl",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "swift/test-bootstrap",
		language: "swift",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "swift/test-bootstrap",
		language: "swift",
		inputs:   "the Python property-engine conformance script used by Swift bootstrap tests",
		matches:  isPbtConformanceScript,
		paths:    []string{pbtConformanceScriptPath},
	},
	{
		name:     "perl/test-bootstrap",
		language: "perl",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "lua/test_bootstrap",
		language: "lua",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "lua/test_bootstrap",
		language: "lua",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "elixir/test_bootstrap",
		language: "elixir",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "lua/test_bootstrap",
		language: "lua",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "perl/test-bootstrap",
		language: "perl",
		inputs:   "the Go fuzz engine's reference-vector table its differential test parses",
		matches:  isGoFuzzReferenceVectors,
		paths:    goFuzzReferenceVectorPaths,
	},
	{
		name:     "lua/test_bootstrap",
		language: "lua",
		inputs:   "the Go fuzz engine's reference-vector table its differential test parses",
		matches:  isGoFuzzReferenceVectors,
		paths:    goFuzzReferenceVectorPaths,
	},
	{
		name:     "ruby/test_bootstrap",
		language: "ruby",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "swift/test-bootstrap",
		language: "swift",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "swift/test-bootstrap",
		language: "swift",
		inputs:   "the Python fuzz-engine conformance script used by Swift bootstrap tests",
		matches:  isFuzzConformanceScript,
		paths:    []string{fuzzConformanceScriptPath},
	},
	{
		name:     "swift/test-bootstrap",
		language: "swift",
		inputs:   "the Go fuzz engine's reference-vector table its differential test parses",
		matches:  isGoFuzzReferenceVectors,
		paths:    goFuzzReferenceVectorPaths,
	},
	{
		name:     "ruby/test_bootstrap",
		language: "ruby",
		inputs:   "the Go fuzz engine's reference-vector table its differential test parses",
		matches:  isGoFuzzReferenceVectors,
		paths:    goFuzzReferenceVectorPaths,
	},
	{
		name:     "haskell/test-bootstrap",
		language: "haskell",
		inputs:   "the shared pbt-v1 property-engine conformance corpus",
		matches:  isPbtV1Corpus,
		paths:    pbtV1CorpusPaths,
	},
	{
		name:     "elixir/test_bootstrap",
		language: "elixir",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "elixir/test_bootstrap",
		language: "elixir",
		inputs:   "the Go fuzz engine's reference-vector table its differential test parses",
		matches:  isGoFuzzReferenceVectors,
		paths:    goFuzzReferenceVectorPaths,
	},
	{
		name:     "kotlin/test-bootstrap",
		language: "kotlin",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "csharp/test-bootstrap",
		language: "csharp",
		inputs:   "the shared fuzz-v1 fuzz-engine conformance corpus",
		matches:  isFuzzV1Corpus,
		paths:    fuzzV1CorpusPaths,
	},
	{
		name:     "csharp/test-bootstrap",
		language: "csharp",
		inputs:   "the Go fuzz engine's reference-vector table its differential test parses",
		matches:  isGoFuzzReferenceVectors,
		paths:    goFuzzReferenceVectorPaths,
	},
	{
		name:     "csharp/test-bootstrap",
		language: "csharp",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "rust/test-bootstrap",
		language: "rust",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "dart/test-bootstrap",
		language: "dart",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "java/test-bootstrap",
		language: "java",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "swift/test-bootstrap",
		language: "swift",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "elixir/test_bootstrap",
		language: "elixir",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "haskell/test-bootstrap",
		language: "haskell",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "perl/test-bootstrap",
		language: "perl",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "ruby/test_bootstrap",
		language: "ruby",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "go/test-bootstrap",
		language: "go",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "kotlin/test-bootstrap",
		language: "kotlin",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "c/test-bootstrap",
		language: "c",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "cpp/test-bootstrap",
		language: "cpp",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "fsharp/test-bootstrap",
		language: "fsharp",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:     "ocaml/test-bootstrap",
		language: "ocaml",
		inputs:   "the TF01 self-corpus and its Python reference",
		matches:  isTestBootstrapInput,
		paths:    testBootstrapPaths,
	},
	{
		name:      "rust/warrant-grammar",
		language:  "rust",
		inputs:    "canonical Warrant grammars, v0 reader documents and bound Rust evidence files, syntax corpus, vector fixtures, and the shared negative-control checker",
		matches:   isWarrantGrammarInput,
		paths:     warrantGrammarPaths,
		treePaths: warrantGrammarTreePaths,
		globs:     warrantGrammarReaderGlobs,
	},
	{
		// The hardware Warrant documents warrant-bitblast's differential and hardware tests
		// bit-blast and compare (the tests read them from disk, outside the package directory).
		name:      "rust/warrant-bitblast",
		language:  "rust",
		inputs:    "the hardware Warrant documents under code/specs/hardware read by the differential and hardware tests",
		matches:   isWarrantBitblastHardwareInput,
		paths:     warrantBitblastHardwarePaths,
		treePaths: warrantBitblastHardwarePaths,
	},
	{
		// warrant-machine's BUILD and tests re-derive the Ingot-4 receipt from its document.
		// The bitblast row above does not reach it: an input consumer is selected without its
		// dependents, so it needs a row of its own.
		name:     "rust/warrant-machine",
		language: "rust",
		inputs:   "the Ingot-4 claim document and receipt its BUILD and tests check, and the two-clock refinement fixture its sources and tests embed",
		matches:  isWarrantMachineSpecInput,
		paths:    warrantMachineSpecPaths,
	},
	{
		name:      "rust/cpu-lockstep",
		language:  "rust",
		inputs:    "the Ingot-4 golden program corpus its integration test reads",
		matches:   isIngot4GoldenInput,
		paths:     ingot4GoldenPaths,
		treePaths: ingot4GoldenPaths,
	},
	{
		name:      "rust/ingot4-isa",
		language:  "rust",
		inputs:    "the Ingot-4 golden program corpus its lockstep test embeds",
		matches:   isIngot4GoldenInput,
		paths:     ingot4GoldenPaths,
		treePaths: ingot4GoldenPaths,
	},
	{
		name:     "rust/programs/vos-model-sat",
		language: "rust",
		inputs:   "the hardware-profile refusal document its lane test embeds and the VOS30 specification its lane test reads",
		matches:  isVosModelSatSpecInput,
		paths:    slices.Concat(vosHardwareRefusalPaths, vosModelSatSpecReadPaths),
	},
	{
		name:     "rust/test-bootstrap",
		language: "rust",
		inputs:   "the fuzz-v1 and pbt-v1 corpora its tests embed",
		matches:  isTestBootstrapRustCorpusInput,
		paths:    testBootstrapRustCorpusPaths,
	},
	{
		name:     "rust/twig-type-checker",
		language: "rust",
		inputs:   "the Warrant documents its binding tests embed",
		matches:  isTwigTypeCheckerWarrantInput,
		paths:    twigTypeCheckerWarrantPaths,
	},
	{
		name:     "rust/warrant-corpus-gen",
		language: "rust",
		inputs:   "the specifications and fixtures its tests embed",
		matches:  isWarrantCorpusGenEmbeddedInput,
		paths:    warrantCorpusGenEmbeddedPaths,
	},
	{
		name:     "rust/warrant-ir",
		language: "rust",
		inputs:   "the hash-functions Warrant document its proof test embeds",
		matches:  isWarrantIRHashFunctionsInput,
		paths:    warrantIRHashFunctionsPaths,
	},
	// Spec files read by Rust crates through include_str!, include_bytes! or a
	// run-time read in a test or BUILD command (#24162).
	specInputRow("rust/adj-lang", "the shipped formula libraries its sources embed and its tests walk",
		[]string{"code/specs/data/adj-formula-stdlib"}),
	specInputRow("rust/adj-lang-cli", "the shipped libraries, examples and provenance objects its tests read",
		[]string{
			"code/specs/data/adj-argument-ir",
			"code/specs/data/adj-constraints-decompose-run/results",
			"code/specs/data/adj-facts-stdlib",
			"code/specs/data/adj-formula-stdlib",
			"code/specs/data/adj-language-expansion/examples",
			"code/specs/data/adj-stdlib-provenance/cas",
			"code/specs/data/context-precedence",
			"code/specs/data/papers",
		},
		"code/specs/data/adj-stdlib-provenance/manifest.json",
		"code/specs/data/mycin-2026/recall/anemia-edges.adj",
		"code/specs/data/mycin-2026/recall/anemia-recall.query.adj",
		"code/specs/data/mycin-2026/recall/coag-edges.adj",
		"code/specs/data/mycin-2026/recall/coag-recall.query.adj",
		"code/specs/data/mycin-2026/recall/endocrine-edges.adj",
		"code/specs/data/mycin-2026/recall/endocrine-recall.query.adj",
		"code/specs/data/mycin-2026/recall/iem-edges.adj",
		"code/specs/data/mycin-2026/recall/iem-recall.query.adj",
		"code/specs/data/mycin-2026/recall/vitamin-edges.adj",
		"code/specs/data/mycin-2026/recall/vitamin-recall.query.adj"),
	specInputRow("rust/arc2d", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/geometry2d-v1/cases.json"),
	specInputRow("rust/barcode-layout-1d", "the files its tests read at run time",
		nil,
		"code/specs/fixtures/barcode-layout-1d-v1/cases.json"),
	specInputRow("rust/canonical-cbor", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/canonical-cbor-v1/canonical_cbor_vectors.h"),
	specInputRow("rust/capability-cage", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/capability-security-v1/taxonomy.json"),
	specInputRow("rust/capability-runtime-conformance", "the files its tests read at run time",
		nil,
		"code/specs/VER08b-runtime-capability-conformance.md"),
	specInputRow("rust/chacha20-poly1305", "the files its tests read at run time",
		nil,
		"code/specs/fixtures/se04-xchacha20-poly1305-v1/cases.json"),
	specInputRow("rust/content_addressable_storage", "the files its tests read at run time",
		nil,
		"code/specs/fixtures/cas-addresses-v1/vectors.json"),
	specInputRow("rust/der-asn1", "the files its tests read at run time",
		nil,
		"code/specs/fixtures/der-asn1-v1/cases.json",
		"code/specs/fixtures/der-tlv-v1/cases.json"),
	specInputRow("rust/der-tlv", "the files its tests read at run time",
		nil,
		"code/specs/fixtures/der-tlv-v1/cases.json"),
	specInputRow("rust/hw-proof", "the files its tests read at run time",
		nil,
		"code/specs/VER18-hardware-proofs.md"),
	specInputRow("rust/ingot4-netlist", "the Ingot-4 golden program corpus its tests read",
		ingot4GoldenPaths),
	specInputRow("rust/itf", "the files its tests read at run time",
		nil,
		"code/specs/fixtures/barcode-symbologies-v1/cases.json"),
	specInputRow("rust/matrix-cpu", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/backend-parity-v1/matrix-ir/00-dense-batch.graph.json",
		"code/specs/fixtures/backend-parity-v1/payloads/00-expected-output.f32le.hex",
		"code/specs/fixtures/backend-parity-v1/payloads/00-input-x.f32le.hex"),
	specInputRow("rust/mosaic-compile", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/mosaic-compile.json"),
	specInputRow("rust/mosaic-package-manifest", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/UI29-primitive-kernel.md"),
	specInputRow("rust/music-machine-core", "the files its tests read at run time",
		[]string{"code/specs/fixtures/music-machine"}),
	specInputRow("rust/music-machine-ffi", "the files its tests read at run time",
		[]string{"code/specs/fixtures/music-machine"}),
	specInputRow("rust/neural-framework", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/neural-framework-v1/checkpoints.json",
		"code/specs/fixtures/neural-framework-v1/dense.json"),
	specInputRow("rust/nib-compiler", "the Ingot-4 golden program corpus its tests read",
		ingot4GoldenPaths),
	specInputRow("rust/oauth", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/oauth-provider-metadata-v1/cases.json"),
	specInputRow("rust/programs/ingot4-golden", "the Ingot-4 specification and golden corpus its tests and check command read",
		ingot4GoldenPaths,
		"code/specs/PF46-ingot-4-cpu.md"),
	specInputRow("rust/programs/ingot4-tt-package", "the Ingot-4 golden corpus its tests and check command read",
		ingot4GoldenPaths),
	specInputRow("rust/programs/neural-fixture-consumer", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/neural-learning-v1/labs/00-weighted-neuron.json"),
	specInputRow("rust/regex-engine", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/SAFEX00-checked-pattern-language.md",
		"code/specs/fixtures/safex-v0/source_tokens.json"),
	specInputRow("rust/required-capabilities-compiler", "the CLI specification its BUILD command loads",
		nil,
		"code/specs/required-capabilities-compiler.json"),
	specInputRow("rust/sha512", "the files its tests read at run time",
		nil,
		"code/specs/fixtures/sha512-v1/cases.txt"),
	specInputRow("rust/smart-home-onvif-integration", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/smart-home-onvif-origin-v1/cases.json"),
	specInputRow("rust/vault-pm-format", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/vault-pm-format-v1.hex"),
	specInputRow("rust/vault-pm-storage", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/vault-pm-storage-v1.json"),
	specInputRow("rust/vos-shape-check", "the files its tests read at run time",
		nil,
		"code/specs/VOS03-component-shape-checker.md"),
	specInputRow("rust/websocket-core", "the files it embeds with include_str! or include_bytes!",
		nil,
		"code/specs/fixtures/websocket-core-v1/cases.json"),
	specInputRow("rust/x509-extension", "the files its tests read at run time",
		nil,
		"code/specs/fixtures/x509-extension-v1/cases.json",
		"code/specs/fixtures/der-asn1-v1/cases.json"),
	specInputRow("rust/zip", "the files its tests read at run time",
		nil,
		"code/specs/fixtures/zip-raw-rfc1951-v1/cases.json"),
	{
		name:      "rust/ca-assurance-report",
		language:  "rust",
		inputs:    "the VER13 catalogue and proposal, ingot4 hardware manifest and receipts, adopter evidence, Warrant lanes, fixed-point evidence and compiled weakness registry its tests read",
		matches:   isCaAssuranceReporterInput,
		paths:     caAssuranceReporterRepositoryInputs(),
		treePaths: caAssuranceReporterTreeInputs(),
	},
	{
		name:      "rust/warrant-ir",
		language:  "rust",
		inputs:    "the fixed-point Warrant model, source tree and evidence bindings read by its proof integration test",
		matches:   isFixedPointWarrantIRInput,
		paths:     fixedPointWarrantIRInputs,
		treePaths: fixedPointWarrantIRTreePaths,
	},
	{
		name:     "rust/arithmetic",
		language: "rust",
		inputs:   "the Warrant consumer registry its assurance_report.json lists lane rungs from (VER04i 8.3)",
		matches:  isWarrantLaneRegistryInput,
		paths:    warrantLaneRegistryPaths,
	},
	{
		name:     "rust/ct-compare",
		language: "rust",
		inputs:   "the Warrant consumer registry its assurance_report.json lists lane rungs from (VER04i 8.3)",
		matches:  isWarrantLaneRegistryInput,
		paths:    warrantLaneRegistryPaths,
	},
	{
		name:     "rust/gf256",
		language: "rust",
		inputs:   "the Warrant consumer registry its assurance_report.json lists lane rungs from (VER04i 8.3)",
		matches:  isWarrantLaneRegistryInput,
		paths:    warrantLaneRegistryPaths,
	},
	{
		name:     "rust/logic-gates",
		language: "rust",
		inputs:   "the Warrant consumer registry its assurance_report.json lists lane rungs from (VER04i 8.3)",
		matches:  isWarrantLaneRegistryInput,
		paths:    warrantLaneRegistryPaths,
	},
	{
		name:     "rust/lzw",
		language: "rust",
		inputs:   "the Warrant consumer registry its assurance_report.json lists lane rungs from (VER04i 8.3)",
		matches:  isWarrantLaneRegistryInput,
		paths:    warrantLaneRegistryPaths,
	},
	{
		name:     "rust/wasm-leb128",
		language: "rust",
		inputs:   "the Warrant consumer registry its assurance_report.json lists lane rungs from (VER04i 8.3)",
		matches:  isWarrantLaneRegistryInput,
		paths:    warrantLaneRegistryPaths,
	},
	{
		name:     "python/warrant-corpus",
		language: "python",
		inputs:   "the Warrant spec, corpus and consumer registry its tests run",
		matches:  isWarrantPythonRunnerInput,
		paths:    warrantPythonLaneCorpusPaths,
	},
	{
		name:     "python/warrant-oracle",
		language: "python",
		inputs:   "the adopter Warrant specs, the v1 ct-compare corpus, each adopter's bindings and committed v2 fixture the oracle gates (warrantAdopters), and the conformance fixture with the v1 checker and its tests its BUILD runs (S5b)",
		matches:  isWarrantOracleInput,
		paths:    warrantOracleRowPaths,
	},
	{
		name:     "rust/warrant-corpus-gen",
		language: "rust",
		inputs:   "each adopter's spec, bindings and committed v2 fixture its BUILD --check regenerates (VER04r 16.8, D32; warrantAdopters), and the oracle's accept-blind, fixed-forms, omit-example, tuple-forms, fixed-eval, off-by-one-consumed, scalar-faults, data-forms and data-eval fixtures its tests reproduce",
		matches:  isWarrantCorpusGenInput,
		paths:    warrantCorpusGenPaths,
	},
	{
		name:     "python/ct-compare",
		language: "python",
		inputs:   "the Warrant spec, corpus, consumer registry and the shared Python runner",
		matches:  isWarrantPythonLanePilotInput,
		paths:    warrantPythonLanePilotPaths,
	},
	{
		name:     "typescript/warrant-corpus",
		language: "typescript",
		inputs:   "the Warrant spec, corpus and consumer registry its tests run",
		matches:  isWarrantTypeScriptRunnerInput,
		paths:    warrantTypeScriptLaneCorpusPaths,
	},
	{
		name:     "typescript/ct-compare",
		language: "typescript",
		inputs:   "the Warrant spec, corpus, consumer registry and the shared TypeScript runner",
		matches:  isWarrantTypeScriptLanePilotInput,
		paths:    warrantTypeScriptLanePilotPaths,
	},
	{
		name:     "rust/programs/warrant-layout-dump",
		language: "rust",
		inputs:   "the shared warrant-layout-v1 fixtures whose expected answers it checks",
		matches:  isWarrantLayoutFixture,
		paths:    warrantLayoutFixturePaths,
	},
	{
		name:     "go/warrant-syntax",
		language: "go",
		inputs:   "the shared warrant-layout-v1 fixtures its differential tests compare against",
		matches:  isWarrantLayoutFixture,
		paths:    warrantLayoutFixturePaths,
	},
	{
		name:     "go/warrant-corpus",
		language: "go",
		inputs:   "the Warrant spec, corpus and consumer registry its tests run",
		matches:  isWarrantGoRunnerInput,
		paths:    warrantGoLaneCorpusPaths,
	},
	{
		name:     "go/ct-compare",
		language: "go",
		inputs:   "the Warrant spec, corpus, consumer registry and the shared Go runner",
		matches:  isWarrantGoLanePilotInput,
		paths:    warrantGoLanePilotPaths,
	},
}

// isMicrobenchmarkPairsFixture matches only the canonical, externally owned
// paired-results fixture. It is an exact file input: neighboring names,
// directory paths, and noncanonical spellings must not select these tests.
func isMicrobenchmarkPairsFixture(changed string) bool {
	return changed == microbenchmarkPairsFixturePath
}

// isWasmMicrobenchmarkConsumer matches only the external host script that the
// WASM package BUILD executes against its emitted artifact.
func isWasmMicrobenchmarkConsumer(changed string) bool {
	return changed == wasmMicrobenchmarkConsumerPath
}

var microbenchmarkExperimentPlanPaths = []string{
	"code/benchmarks/microbenchmarks/learning-plan.json",
	"code/benchmarks/microbenchmarks/smoke-plan.json",
}

func isMicrobenchmarkExperimentPlan(changed string) bool {
	for _, input := range microbenchmarkExperimentPlanPaths {
		if changed == input {
			return true
		}
	}
	return false
}

func historicalUnixFixtureRow(language string) repositoryInputConsumer {
	name := language + "/unix-history-simulator"
	return historicalUnixFixturePackageRow(name, language)
}

func historicalUnixFixturePackageRow(name, language string) repositoryInputConsumer {
	return repositoryInputConsumer{
		name: name, language: language,
		inputs:  "the shared HOS-002 historical Unix replay fixture",
		matches: isHistoricalUnixFixture,
		paths:   []string{historicalUnixFixturePath},
	}
}

func historicalUnixAdapterRow(language, adapterPath string) repositoryInputConsumer {
	return historicalUnixAdapterPackageRow(language+"/unix-history-simulator", language, adapterPath)
}

func historicalUnixAdapterPackageRow(name, language, adapterPath string) repositoryInputConsumer {
	return repositoryInputConsumer{
		name: name, language: language,
		inputs:  "the external historical Unix fixture adapter used by this package recipe",
		matches: exactRepositoryPath(adapterPath),
		paths:   []string{adapterPath},
	}
}

func historicalUnixReplayRow(language string) repositoryInputConsumer {
	return historicalUnixReplayPackageRow(language+"/unix-history-simulator", language)
}

func historicalUnixReplayPackageRow(name, language string) repositoryInputConsumer {
	return repositoryInputConsumer{
		name: name, language: language,
		inputs:  "the shared historical Unix replay helper invoked by this package BUILD",
		matches: exactRepositoryPath(historicalUnixReplayPath),
		paths:   []string{historicalUnixReplayPath},
	}
}

func historicalUnixElixirDriverRow() repositoryInputConsumer {
	return repositoryInputConsumer{
		name: "elixir/unix_history_simulator", language: "elixir",
		inputs:  "the Elixir fixture build and replay driver",
		matches: exactRepositoryPath(historicalUnixElixirBuildPath),
		paths:   []string{historicalUnixElixirBuildPath},
	}
}

func historicalUnixBuildNativeRow(language string) repositoryInputConsumer {
	return repositoryInputConsumer{
		name: language + "/unix-history-simulator", language: language,
		inputs:  "the shared historical Unix native build driver invoked by this package",
		matches: exactRepositoryPath(historicalUnixBuildNativePath),
		paths:   []string{historicalUnixBuildNativePath},
	}
}

func historicalUnixBuildDotnetRow(language string) repositoryInputConsumer {
	return repositoryInputConsumer{
		name: language + "/unix-history-simulator", language: language,
		inputs:  "the shared .NET historical Unix adapter build driver invoked by this package",
		matches: exactRepositoryPath(historicalUnixBuildDotnetPath),
		paths:   []string{historicalUnixBuildDotnetPath},
	}
}

func historicalUnixBuildOcamlSwiftRow(language string) repositoryInputConsumer {
	return repositoryInputConsumer{
		name:     language + "/unix-history-simulator",
		language: language,
		inputs:   "the shared OCaml/Swift BUILD and fixture-replay driver",
		matches:  exactRepositoryPath(historicalUnixBuildOcamlSwiftPath),
		paths:    []string{historicalUnixBuildOcamlSwiftPath},
	}
}

func exactRepositoryPath(expected string) func(string) bool {
	return func(changed string) bool { return changed == expected }
}

func isHistoricalUnixFixture(changed string) bool {
	return changed == historicalUnixFixturePath
}

func isHistoricalUnixWasmCompilerInput(changed string) bool {
	if path.Clean(changed) != changed {
		return false
	}
	for _, input := range historicalUnixWasmCompilerFiles {
		if changed == input {
			return true
		}
	}
	for _, tree := range historicalUnixWasmCompilerTrees {
		if changed == tree || strings.HasPrefix(changed, tree+"/") {
			return true
		}
	}
	return false
}

func isHistoricalWebVectors(changed string) bool {
	return changed == historicalWebVectorsPath
}

func isHistoricalWebRustInput(changed string) bool {
	return slices.Contains(historicalWebRustInputPaths, changed)
}

func isHistoricalWebTwigHTTP09Input(changed string) bool {
	return changed == historicalWebTwigHTTP09SourcePath || changed == historicalWebVectorsPath
}

func isPbtConformanceScript(changed string) bool {
	return changed == pbtConformanceScriptPath
}

func isFuzzConformanceScript(changed string) bool {
	return changed == fuzzConformanceScriptPath
}

func isHistoricalWebPythonInput(changed string) bool {
	return slices.Contains(historicalWebPythonInputPaths, changed)
}

func isHistoricalWebGoInput(changed string) bool {
	return slices.Contains(historicalWebGoInputPaths, changed)
}

func isTls13HkdfLabelInput(changed string) bool {
	return changed == tls13HkdfLabelCasesPath || changed == tls13HkdfLabelOraclePath
}

func isTlsLimbArithmeticInput(changed string) bool {
	return changed == tlsLimbArithmeticCasesPath || changed == tlsLimbArithmeticOraclePath ||
		changed == tlsLimbMultiplyCasesPath || changed == tlsLimbMultiplyOraclePath
}

func isTlsP256FieldInput(changed string) bool {
	return changed == tlsP256FieldCasesPath || changed == tlsP256FieldOraclePath ||
		changed == tlsP256FieldMulCasesPath || changed == tlsP256FieldMulOraclePath ||
		changed == tlsP256FieldSquareInverseCasesPath || changed == tlsP256FieldSquareInverseOraclePath
}

func isOSArchitectureFixtureInput(changed string) bool {
	switch changed {
	case osArchitectureProfilesPath, osArchitectureVerifyPath,
		osMachineBoardsPath, osMachineVerifyPath,
		osMachineRiscvPath, osMachineRiscvVerifyPath:
		return true
	default:
		return false
	}
}

func isGoOSArchitectureFixtureInput(changed string) bool {
	return changed == osArchitectureProfilesPath || changed == osArchitectureGoConformancePath
}

func isGoVirtualIOFixtureInput(changed string) bool {
	return changed == virtualIOFixturePath || changed == virtualIOGoReplayPath
}

func isPythonOSArchitectureFixtureInput(changed string) bool {
	return changed == osArchitectureProfilesPath || changed == osArchitecturePythonVerifyPath
}

func isPythonVirtualIOFixtureInput(changed string) bool {
	return changed == virtualIOFixturePath || changed == virtualIOPythonReplayPath
}

func isPythonOpenFileDescriptionFixtureInput(changed string) bool {
	return changed == openFileDescriptionFixturePath || changed == openFileDescriptionPythonReplayPath
}

func isPythonProcessTableFixtureInput(changed string) bool {
	return changed == processTableFixturePath || changed == processTablePythonReplayPath
}

func isPythonVirtualDeadlineQueueFixtureInput(changed string) bool {
	return changed == virtualDeadlineFixturePath || changed == virtualDeadlinePythonReplayPath
}

func isPythonSleeperWakeupFixtureInput(changed string) bool {
	return changed == sleeperWakeupFixturePath ||
		changed == sleeperWakeupPythonReplayPath ||
		changed == sleeperWakeupPythonMachinePath
}

func isRustRiscvD05Input(changed string) bool {
	return changed == goRiscvD05FixtureInputPath
}

func isBoardVMIREvidenceInput(changed string) bool {
	for _, path := range boardVMIREvidencePaths {
		if changed == path {
			return true
		}
	}
	for _, tree := range boardVMIREvidenceTreePaths {
		if strings.HasPrefix(changed, tree+"/") {
			return true
		}
	}
	return false
}

func isBoardVMProtocolCorpusInput(changed string) bool {
	if path.Clean(changed) != changed || strings.Contains(changed, `\`) {
		return false
	}
	for _, path := range boardVMProtocolEvidencePaths {
		if changed == path || slices.Contains(boardVMProtocolEvidenceTreePaths, path) && strings.HasPrefix(changed, path+"/") {
			return true
		}
	}
	return false
}

func csharpBoardVMProtocolStaticInputPaths() []string {
	return []string{
		boardVMCSharpBVM13Path,
		boardVMCSharpBVM01Path,
		boardVMCSharpBVM09Path,
		boardVMCSharpTestBootstrapProject,
		boardVMCSharpSdkSelectorPath,
		boardVMCSharpSdkSelectorTestsPath,
		boardVMCSharpWorkflowPath,
		boardVMProtocolVectorsPath,
		boardVMProtocolReferencePath,
	}
}

func isBoardVMProtocolVectorsInput(changed string) bool {
	return changed == boardVMProtocolVectorsPath || changed == boardVMProtocolReferencePath
}

func isCSharpBoardVMProtocolInput(changed string) bool {
	for _, path := range csharpBoardVMProtocolStaticInputPaths() {
		if changed == path {
			return true
		}
	}
	return isCSharpTestBootstrapSource(changed)
}

func isCSharpTestBootstrapSource(changed string) bool {
	const prefix = "code/packages/csharp/test-bootstrap/"
	if !strings.HasPrefix(changed, prefix) || strings.Contains(changed, `\`) || path.Clean(changed) != changed {
		return false
	}
	relative := strings.TrimPrefix(changed, prefix)
	parts := strings.Split(relative, "/")
	if len(parts) == 0 || parts[0] == "" {
		return false
	}
	for _, component := range parts[:len(parts)-1] {
		if strings.HasPrefix(component, ".") {
			return false
		}
	}
	rootName := parts[0]
	var asciiLower strings.Builder
	for _, r := range rootName {
		if r >= 'A' && r <= 'Z' {
			r += 'a' - 'A'
		}
		asciiLower.WriteRune(r)
	}
	if asciiLower.String() == "tests" || asciiLower.String() == "cli" || asciiLower.String() == "bin" || asciiLower.String() == "obj" {
		return false
	}
	return strings.HasSuffix(relative, ".cs") || strings.HasSuffix(relative, ".cS") ||
		strings.HasSuffix(relative, ".Cs") || strings.HasSuffix(relative, ".CS")
}

func isBoardVMBluetoothWriteControlInput(changed string) bool {
	for _, input := range boardVMBluetoothWriteControlPaths {
		if changed == input {
			return true
		}
	}
	for _, input := range boardVMBluetoothOptionalRefusalPaths {
		if changed == input || strings.HasPrefix(changed, input+"/") {
			return true
		}
	}
	return false
}

func isBoardVMResponseExchangeInput(changed string) bool {
	return changed == boardVMResponseExchangesPath
}

func isBoardVMPingSessionFixtureInput(changed string) bool {
	return changed == boardVMPingSessionFixturePath
}

func isJavaBoardVMProtocolInput(changed string) bool {
	for _, path := range javaBoardVMProtocolInputPaths {
		if changed == path {
			return true
		}
	}
	return false
}

func isBoardVMTypeScriptInputControl(changed string) bool {
	return changed == boardVMTypeScriptBaseConfigPath || changed == boardVMTypeScriptInputControlsPath || changed == boardVMTypeScriptInputSupervisorPath
}

// repositoryFileInputsExcludingTrees partitions one registered path list into
// file inputs and typed recursive trees without inferring kinds from disk.
func repositoryFileInputsExcludingTrees(paths, trees []string) []string {
	files := make([]string, 0, len(paths))
	for _, path := range paths {
		if !slices.Contains(trees, path) {
			files = append(files, path)
		}
	}
	return files
}

func isBoardVMClientResetControlInput(changed string) bool {
	return changed == boardVMClientResetControlsPath ||
		changed == boardVMClientResetControlsTestPath ||
		changed == boardVMClientResetMetadataHelperPath ||
		changed == boardVMClientResetMetadataTestPath ||
		changed == boardVMClientResetMetadataFixturePath ||
		changed == boardVMTypeScriptInputSupervisorPath ||
		changed == boardVMClientRustCargoConfigPath
}

func isRustRiscvDmemReadyInput(changed string) bool {
	for _, path := range rustRiscvDmemReadyPaths {
		if changed == path {
			return true
		}
	}
	return false
}

func isRustRiscvD07TopologyInput(changed string) bool {
	return changed == goRiscvTopologyInputPath
}

func isTypeScriptRiscvD05Input(changed string) bool {
	return changed == riscvD05InputPath || changed == riscvD05TypeScriptAdapterPath
}

func isTypeScriptRv32iTopologyInput(changed string) bool {
	return changed == goRiscvTopologyInputPath || changed == rv32iTopologyTypeScriptAdapterPath
}

func isTypeScriptRiscvAdapterInput(changed string) bool {
	return isTypeScriptRiscvD05Input(changed) || isTypeScriptRv32iTopologyInput(changed)
}

func isTypeScriptRiscvWorkbenchInput(changed string) bool {
	return isTypeScriptRiscvD05Input(changed) || changed == goRiscvTopologyInputPath || changed == osArchitectureProfilesPath
}

func isGoRiscvD05FixtureInput(changed string) bool {
	for _, path := range goRiscvD05FixturePaths {
		if changed == path {
			return true
		}
	}
	return false
}

func isGoRiscvDmemReadyFixtureInput(changed string) bool {
	for _, path := range goRiscvDmemReadyFixturePaths {
		if changed == path {
			return true
		}
	}
	return false
}

func isGoGMNAABatchMonitorFixtureInput(changed string) bool {
	return changed == gmnaaBatchFixturePath || changed == gmnaaGoReplayPath
}

func isGoRiscvTopologyFixtureInput(changed string) bool {
	for _, path := range goRiscvTopologyFixturePaths {
		if changed == path {
			return true
		}
	}
	return false
}

func isGoRV32IBranchDepthInput(changed string) bool {
	return changed == rv32iBranchDepthInputPath || changed == rv32iBranchDepthGoAdapterPath
}

// repositoryInputsForPackage returns exact repository-relative files that
// package tests read and that must participate in the fallback cache key.
// Absence-sensitive BLE refusal paths are intentionally excluded here because
// their bytes are added by the root-aware BLE hash dispatcher only when present.
func repositoryInputsForPackage(packageName string) []string {
	if packageName == "typescript/capability-ts-generator" {
		return snapshotCatalogRepositoryInputs()
	}
	if packageName == "rust/board-vm-device" || packageName == "rust/board-vm-loopback" {
		return []string{boardVMPingSessionFixturePath}
	}
	if packageName == "rust/board-vm-bluetooth" {
		return append([]string(nil), boardVMBluetoothWriteControlPaths...)
	}
	if packageName == "python/warrant-oracle" {
		// Its bounded CRC checker runs Cargo from a temporary mirror, so it must
		// pass this repository linker configuration explicitly with --config.
		return []string{warrantOracleCargoConfig}
	}
	if packageName == "java/board-vm-protocol" {
		return append([]string(nil), javaBoardVMProtocolInputPaths...)
	}
	if packageName == "go/programs/microbenchmark-experiments" {
		return microbenchmarkExperimentPlanPaths
	}
	if packageName == "rust/adl-prelude" {
		return append([]string(nil), adlPreludePifPaths...)
	}
	if packageName == "rust/riscv-simulator" {
		inputs := []string{goRiscvD05FixtureInputPath}
		inputs = append(inputs, rustRiscvDmemReadyPaths...)
		return append(inputs, goRiscvTopologyInputPath)
	}
	if packageName == "go/riscv-simulator" {
		inputs := append([]string(nil), goRiscvD05FixturePaths...)
		inputs = append(inputs, goRiscvDmemReadyPackagePaths...)
		inputs = append(inputs, goRiscvTopologyFixturePaths...)
		return append(inputs, rv32iBranchDepthGoPaths...)
	}
	if packageName == "go/os-architecture-simulator" {
		return []string{
			osArchitectureProfilesPath, osArchitectureGoConformancePath,
			virtualIOFixturePath, virtualIOGoReplayPath,
		}
	}
	if packageName == "go/gmnaa-io-batch-monitor" {
		return []string{gmnaaBatchFixturePath, gmnaaGoReplayPath}
	}
	if packageName == "python/os-architecture-simulator" {
		return []string{osArchitectureProfilesPath, osArchitecturePythonVerifyPath}
	}
	if packageName == "python/virtual-io-profiles" {
		return []string{virtualIOFixturePath, virtualIOPythonReplayPath}
	}
	if packageName == "python/open-file-description" {
		return append([]string(nil), openFileDescriptionPythonPaths...)
	}
	if packageName == "python/process-table" {
		return []string{processTableFixturePath, processTablePythonReplayPath}
	}
	if packageName == "python/virtual-deadline-queue" {
		return []string{virtualDeadlineFixturePath, virtualDeadlinePythonReplayPath}
	}
	if packageName == "python/sleeper-wakeup-profile" {
		return []string{
			sleeperWakeupFixturePath,
			sleeperWakeupPythonReplayPath,
			sleeperWakeupPythonMachinePath,
		}
	}
	if packageName == "typescript/os-architecture-simulator" {
		return []string{
			osArchitectureProfilesPath, osArchitectureVerifyPath,
			osMachineBoardsPath, osMachineVerifyPath,
			osMachineRiscvPath, osMachineRiscvVerifyPath,
		}
	}
	if packageName == "typescript/riscv-core-adapter" {
		return []string{
			riscvD05InputPath, riscvD05TypeScriptAdapterPath,
			goRiscvTopologyInputPath, rv32iTopologyTypeScriptAdapterPath,
		}
	}
	if packageName == "typescript/programs/unix-history-simulator" {
		return []string{riscvD05InputPath, goRiscvTopologyInputPath, osArchitectureProfilesPath, riscvD05TypeScriptAdapterPath}
	}
	if packageName == "elixir/unix_history_simulator" {
		return []string{
			historicalUnixFixturePath, historicalUnixReplayPath,
			historicalUnixElixirBuildPath, historicalUnixElixirAdapterPath,
		}
	}
	if packageName == "ruby/unix_history_simulator" {
		return []string{historicalUnixFixturePath}
	}
	if strings.HasSuffix(packageName, "/unix-history-simulator") {
		language := strings.TrimSuffix(packageName, "/unix-history-simulator")
		inputs := []string{historicalUnixFixturePath}
		switch language {
		case "c", "cpp", "java", "lua":
			inputs = append(inputs, historicalUnixReplayPath, historicalUnixBuildNativePath)
			switch language {
			case "c":
				inputs = append(inputs, historicalUnixCAdapterPath)
			case "cpp":
				inputs = append(inputs, historicalUnixCppAdapterPath)
			case "java":
				inputs = append(inputs, historicalUnixJavaAdapterPath)
			case "lua":
				inputs = append(inputs, historicalUnixLuaAdapterPath)
			}
		case "go", "perl", "python", "rust", "typescript":
		case "dart":
			inputs = append(inputs, historicalUnixReplayPath, historicalUnixDartAdapterPath)
		case "kotlin":
			inputs = append(inputs, historicalUnixKotlinAdapterPath)
		case "haskell":
			inputs = append(inputs, historicalUnixReplayPath, historicalUnixHaskellCabalPath, historicalUnixHaskellMainPath)
		case "csharp":
			inputs = append(inputs, historicalUnixReplayPath, historicalUnixBuildDotnetPath, historicalUnixCsharpAdapterPath, historicalUnixCsharpProjectPath)
		case "fsharp":
			inputs = append(inputs, historicalUnixReplayPath, historicalUnixBuildDotnetPath, historicalUnixFsharpAdapterPath, historicalUnixFsharpProjectPath)
		case "ocaml":
			inputs = append(inputs, historicalUnixReplayPath, historicalUnixBuildOcamlSwiftPath, historicalUnixOcamlAdapterPath)
		case "swift":
			inputs = append(inputs, historicalUnixReplayPath, historicalUnixBuildOcamlSwiftPath, historicalUnixSwiftPackagePath, historicalUnixSwiftMainPath)
		case "wasm":
			inputs = append(inputs, historicalUnixReplayPath, historicalUnixWasmAdapterPath, historicalUnixWasmComponentPath)
			inputs = append(inputs, historicalUnixWasmCompilerFiles...)
		default:
			return nil
		}
		return inputs
	}
	switch packageName {
	case "python/network-stack":
		return networkSimulationFixturePaths
	case "rust/warrant-grammar":
		return append([]string(nil), warrantGrammarBoardVMCompatPaths...)
	case "rust/board-vm-ir":
		return append([]string(nil), boardVMIREvidencePaths...)
	case "rust/board-vm-protocol":
		return append([]string(nil), boardVMProtocolEvidencePaths...)
	case "csharp/board-vm-protocol":
		return csharpBoardVMProtocolStaticInputPaths()
	case "typescript/board-vm-client":
		return []string{
			boardVMProtocolVectorsPath,
			boardVMProtocolReferencePath,
			boardVMResponseExchangesPath,
			boardVMTypeScriptBaseConfigPath,
			boardVMTypeScriptInputControlsPath,
			boardVMTypeScriptInputSupervisorPath,
		}
	case "rust/board-vm-client":
		return []string{
			boardVMResponseExchangesPath, boardVMClientResetControlsPath, boardVMClientResetControlsTestPath,
			boardVMClientResetMetadataHelperPath, boardVMClientResetMetadataTestPath, boardVMClientResetMetadataFixturePath,
			boardVMTypeScriptInputSupervisorPath, boardVMClientRustCargoConfigPath,
		}
	case "rust/tls-limb-arithmetic":
		return []string{tlsLimbArithmeticCasesPath, tlsLimbArithmeticOraclePath, tlsLimbMultiplyCasesPath, tlsLimbMultiplyOraclePath}
	case "rust/tls-p256-field":
		return []string{tlsP256FieldCasesPath, tlsP256FieldOraclePath, tlsP256FieldMulCasesPath, tlsP256FieldMulOraclePath, tlsP256FieldSquareInverseCasesPath, tlsP256FieldSquareInverseOraclePath}
	case "rust/pif-prelude":
		return append([]string(nil), pifPreludePifPaths...)
	case "python/tls13-hkdf-label":
		return []string{tls13HkdfLabelCasesPath, tls13HkdfLabelOraclePath}
	case "python/historical-web":
		return append([]string(nil), historicalWebPythonInputPaths...)
	case "go/historical-web":
		return append([]string(nil), historicalWebGoInputPaths...)
	case "rust/historical-web":
		return append([]string(nil), historicalWebRustInputPaths...)
	case "rust/historical-web-twig":
		return []string{historicalWebTwigHTTP09SourcePath, historicalWebVectorsPath}
	case "typescript/historical-web":
		return []string{historicalWebVectorsPath}
	case "ruby/historical_web":
		return []string{historicalWebVectorsPath}
	case "c/historical-web":
		return []string{historicalWebVectorsPath}
	case "cpp/historical-web":
		return []string{historicalWebVectorsPath}
	case "csharp/historical-web":
		return []string{historicalWebVectorsPath}
	case "fsharp/historical-web":
		return []string{historicalWebVectorsPath}
	case "java/historical-web":
		return []string{historicalWebVectorsPath}
	case "kotlin/historical-web":
		return []string{historicalWebVectorsPath}
	case "perl/historical-web":
		return []string{historicalWebVectorsPath}
	case "lua/historical_web":
		return []string{historicalWebVectorsPath}
	case "elixir/historical_web":
		return []string{historicalWebVectorsPath}
	case "haskell/historical-web":
		return []string{historicalWebVectorsPath}
	case "ocaml/historical-web":
		return []string{historicalWebVectorsPath}
	case "dart/historical-web":
		return []string{historicalWebVectorsPath}
	case "swift/historical-web":
		return []string{historicalWebVectorsPath}
	case "dart/pbt":
		return []string{dartPbtV1CasesPath}
	case "dart/fuzz":
		return []string{dartFuzzV1CasesPath}
	case "wasm/microbenchmark":
		return []string{wasmMicrobenchmarkConsumerPath}
	case "go/programs/benchmark-tool", "go/microbenchmark", "go/rank-statistics", "python/microbenchmark", "python/rank-statistics",
		"cpp/microbenchmark", "cpp/rank-statistics", "ruby/microbenchmark", "ruby/rank_statistics",
		"rust/twig-guest-microbenchmark", "rust/wasm-guest-microbenchmark", "rust/microbenchmark", "rust/rank-statistics", "typescript/microbenchmark", "typescript/rank-statistics",
		"c/microbenchmark", "c/rank-statistics", "swift/microbenchmark", "swift/rank-statistics",
		"csharp/microbenchmark", "csharp/rank-statistics",
		"fsharp/microbenchmark", "fsharp/rank-statistics",
		"java/microbenchmark", "java/rank-statistics",
		"kotlin/microbenchmark", "kotlin/rank-statistics",
		"dart/microbenchmark", "dart/rank-statistics",
		"elixir/microbenchmark", "elixir/rank_statistics",
		"lua/microbenchmark", "lua/rank_statistics",
		"perl/microbenchmark", "perl/rank-statistics",
		"haskell/microbenchmark", "haskell/rank-statistics",
		"ocaml/microbenchmark", "ocaml/rank-statistics":
		return []string{microbenchmarkPairsFixturePath}
	case "rust/game-clock":
		return gameClockInputPaths
	case "typescript/game-input-frame":
		return typescriptGameInputFrameInputs
	case "python/nand-flash", "typescript/nand-flash", "c/nand-flash", "cpp/nand-flash", "go/nand-flash":
		return nandFlashFixtureInputs
	case "go/nand-page-program-cuts":
		return nandPageProgramCutsFixtureInputs
	case "go/nand-block-erase-cuts":
		return nandBlockEraseCutsFixtureInputs
	case "python/hdd-simulator", "typescript/hdd-simulator", "c/hdd-simulator", "go/hdd-simulator":
		return hddSimulatorFixtureInputs
	case "go/hdd-write-crash-cuts":
		return hddWriteCrashCutsFixtureInputs
	case "go/nand-read-fault-schedule":
		return nandReadFaultScheduleFixtureInputs
	case "go/nand-factory-bad-blocks":
		return nandFactoryBadBlocksFixtureInputs
	case "go/ftl-erase-budget":
		return ftlEraseBudgetFixtureInputs
	case "go/ftl-allocation-retirement":
		return ftlAllocationRetirementFixtureInputs
	case "go/ftl-page-map":
		return ftlPageMapFixtureInputs
	case "go/ftl-erase-victim":
		return ftlEraseVictimFixtureInputs
	case "go/ftl-evacuation-plan":
		return ftlEvacuationPlanFixtureInputs
	case "go/ftl-nand-relocation":
		return ftlNANDRelocationFixtureInputs
	case "swift/hash-map", "dart/hash-map":
		return swiftHashMapFixtureInputs
	default:
		return nil
	}
}

// repositoryInputTreesForPackage returns narrowly declared external source
// trees. The WAT guest's fixture-side build helper compiles these local Rust
// sources, so edits/additions/deletions must invalidate its package cache.
func repositoryInputTreesForPackage(packageName string) []string {
	if packageName == "rust/warrant-grammar" {
		return append([]string(nil), warrantGrammarTreePaths...)
	}
	if packageName == "rust/board-vm-protocol" {
		return append([]string(nil), boardVMProtocolEvidenceTreePaths...)
	}
	if packageName == "wasm/unix-history-simulator" {
		return append([]string{}, historicalUnixWasmCompilerTrees...)
	}
	return nil
}

// isDt18HashMapInput selects the two exact shared contracts and the
// versioned v1 fixture tree, excluding neighboring spec and fixture names.
func isDt18HashMapInput(changed string) bool {
	if path.Clean(changed) != changed {
		return false
	}
	return changed == "code/specs/DT18-hash-map.md" ||
		changed == "code/specs/DT18-hash-map-dart-profile.md" ||
		strings.HasPrefix(changed, "code/specs/fixtures/hash-map-v1/")
}

// warrantLaneRegistryPaths is the consumer registry. Every Rust package that
// uses ca-assurance-report records one rung per registry lane in its
// assurance_report.json (WD-004b2), so adding, flipping or removing a row
// stales all of their reports; their BUILD runs `--check`, which re-derives the
// rungs. Listed by name because the registry is data no Cargo graph edge sees.
var warrantLaneRegistryPaths = []string{"code/specs/fixtures/ct-compare-warrant-v1/consumers.json"}

// isWarrantLaneRegistryInput is true only for the registry file itself.
func isWarrantLaneRegistryInput(changed string) bool {
	return changed == "code/specs/fixtures/ct-compare-warrant-v1/consumers.json"
}

// The assurance report validates the shared Warrant lane artifacts directly.
func isWarrantAssuranceInput(changed string) bool {
	switch changed {
	case "code/specs/ct-compare.warrant",
		"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.schema.json",
		"code/scripts/tfv.py":
		return true
	}
	return false
}

func isRustWorkspaceCargoInput(changed string) bool {
	for _, input := range rustWorkspaceCargoInputs {
		if changed == input {
			return true
		}
	}
	return false
}

func isFixedPointPackageFile(changed string) bool {
	return changed == "code/packages/rust/fixed-point/Cargo.toml" ||
		changed == "code/packages/rust/fixed-point/effect_certificate.json" ||
		changed == fixedPointBindingsInput ||
		changed == "code/packages/rust/fixed-point/assurance-profile.json" ||
		isUnderExactInputTree(changed, "code/packages/rust/fixed-point/src") ||
		isUnderExactInputTree(changed, "code/packages/rust/fixed-point/evidence")
}

func isUnderExactInputTree(changed, root string) bool {
	return changed == root || strings.HasPrefix(changed, root+"/")
}

// caAssuranceReporterFileInputs lists the exact files that are hashed one by
// one. Every entry must exist: the hasher fails closed on a missing file.
func caAssuranceReporterFileInputs() []string {
	inputs := append([]string{}, warrantAssurancePaths...)
	inputs = append(inputs, caAssuranceCompileInputPaths...)
	inputs = append(inputs, fixedPointReporterFileInputs...)
	return append(inputs, caAssuranceExternalFileInputs()...)
}

// caAssuranceReporterTreeInputs lists the directories hashed recursively.
func caAssuranceReporterTreeInputs() []string {
	trees := append([]string{}, fixedPointReporterTreePaths...)
	return append(trees, caAssuranceExternalTreeInputs()...)
}

// caAssuranceReporterRepositoryInputs is the row's declared (and Kiln-exported)
// path list: the files, the trees, and the lane package directories.
func caAssuranceReporterRepositoryInputs() []string {
	inputs := append(caAssuranceReporterFileInputs(), caAssuranceReporterTreeInputs()...)
	for _, dir := range caAssuranceLanePackages {
		if !containsExactPath(inputs, dir) {
			inputs = append(inputs, dir)
		}
	}
	return inputs
}

// ## What rust/ca-assurance-report reads outside its own directory (#22678)
//
// The build tool picks packages from the paths a diff touches. A file that a
// test reads from somewhere else in the repository is invisible to it unless it
// is listed here. That is not hypothetical: A5 (#22658) added a thirteenth id
// to code/assumptions/ingot4-ids.proposed.json, CI never ran this crate, and
// main carried a stale `assert_eq!(p.ids.len(), 12)` that broke the next pull
// request to build it.
//
// So: if you add a test there that opens a new repository file, add it here.

// caAssuranceAdopters are the sibling crates whose evidence the tests load as
// data. None of them is a Cargo dependency of the reporter for that purpose, so
// the dependency graph cannot be relied on to select it. rust/fixed-point is
// the seventh and is declared with the fixed-point inputs above.
var caAssuranceAdopters = []string{
	"arithmetic", "ct-compare", "gf256", "logic-gates", "lzw", "wasm-leb128",
}

// caAssuranceLanePackages are the polyglot Warrant lanes and their shared
// runners, which the lane loader tests digest. A new file anywhere in one of
// them can fail a load ("uncovered-source"), so the whole directory selects.
var caAssuranceLanePackages = []string{
	"code/packages/go/ct-compare",
	"code/packages/go/warrant-corpus",
	"code/packages/python/ct-compare",
	"code/packages/python/warrant-corpus",
	"code/packages/typescript/ct-compare",
	"code/packages/typescript/warrant-corpus",
}

func caAssuranceExternalFileInputs() []string {
	inputs := []string{
		// test_hardware*.rs and test_brick_cites.rs: the committed claim
		// manifest and the two pinned receipts. The other ingot4-proofs
		// files are not opened.
		"code/programs/rust/ingot4-proofs/evidence/hw-claims.json",
		"code/programs/rust/ingot4-proofs/receipts/blocks.txt",
		"code/programs/rust/ingot4-proofs/receipts/cpu.txt",
		// test_lane_loader.rs: the spec's readiness table and the shared
		// containment cases.
		"code/specs/VER04i-polyglot-warrant-evidence.md",
		"code/specs/fixtures/warrant-corpus-conformance-v1/containment.json",
	}
	for _, name := range caAssuranceAdopters {
		root := "code/packages/rust/" + name
		inputs = append(inputs,
			root+"/Cargo.toml",
			root+"/assurance-profile.json",
			root+"/assurance_report.json",
			root+"/effect_certificate.json",
			root+"/evidence.bindings",
		)
		// ct-compare.warrant is already in warrantAssurancePaths.
		if name != "ct-compare" {
			inputs = append(inputs, "code/specs/"+name+".warrant")
		}
	}
	// The lanes' own root files. Python and TypeScript lanes cannot be hashed
	// as whole trees: a local .venv or node_modules holds symlinks, which the
	// tree hasher refuses. So their root files are listed by name.
	for _, dir := range caAssuranceLanePackages {
		if strings.HasPrefix(dir, "code/packages/go/") {
			continue // the whole directory is a tree input
		}
		inputs = append(inputs, dir+"/BUILD", dir+"/BUILD_windows")
		if strings.HasSuffix(dir, "/ct-compare") {
			inputs = append(inputs, dir+"/evidence.bindings")
		}
		if strings.HasPrefix(dir, "code/packages/python/") {
			inputs = append(inputs, dir+"/pyproject.toml")
		} else {
			inputs = append(inputs, dir+"/package.json", dir+"/tsconfig.json")
		}
	}
	return inputs
}

func caAssuranceExternalTreeInputs() []string {
	trees := []string{
		// The signed catalogue, its two sidecars and the unsigned ingot4
		// proposal. tests/common/mod.rs copies the whole directory.
		"code/assumptions",
		"code/packages/go/ct-compare",
		"code/packages/go/warrant-corpus",
		"code/packages/python/ct-compare/evidence",
		"code/packages/python/ct-compare/src",
		"code/packages/python/ct-compare/tests",
		"code/packages/python/warrant-corpus/src",
		"code/packages/python/warrant-corpus/tests",
		"code/packages/typescript/ct-compare/evidence",
		"code/packages/typescript/ct-compare/src",
		"code/packages/typescript/ct-compare/tests",
		"code/packages/typescript/warrant-corpus/src",
		"code/packages/typescript/warrant-corpus/tests",
	}
	for _, name := range caAssuranceAdopters {
		root := "code/packages/rust/" + name
		trees = append(trees, root+"/evidence", root+"/src")
	}
	return trees
}

func containsExactPath(paths []string, want string) bool {
	for _, p := range paths {
		if p == want {
			return true
		}
	}
	return false
}

// isCaAssuranceReporterInput is the reporter row's selector. Raw Git paths are
// compared exactly, or by whole directory component: lookalike names such as
// code/assumptions-old do not match.
func isCaAssuranceReporterInput(changed string) bool {
	if isFixedPointReporterInput(changed) ||
		containsExactPath(caAssuranceExternalFileInputs(), changed) {
		return true
	}
	for _, list := range [][]string{caAssuranceExternalTreeInputs(), caAssuranceLanePackages} {
		for _, tree := range list {
			if isUnderExactInputTree(changed, tree) {
				return true
			}
		}
	}
	return false
}

func isCaAssuranceCompileInput(changed string) bool {
	return changed == caAssuranceCompileInputPath
}

func isFixedPointReporterInput(changed string) bool {
	return isWarrantAssuranceInput(changed) || isFixedPointPackageFile(changed) ||
		changed == "code/specs/fixed-point.warrant" || isRustWorkspaceCargoInput(changed) ||
		isCaAssuranceCompileInput(changed)
}

func isFixedPointWarrantIRInput(changed string) bool {
	return changed == "code/packages/rust/fixed-point/Cargo.toml" ||
		changed == "code/specs/fixed-point.warrant" ||
		changed == fixedPointBindingsInput ||
		isUnderExactInputTree(changed, "code/packages/rust/fixed-point/src") ||
		isRustWorkspaceCargoInput(changed)
}

// warrantAdopter is one row of warrantAdopters: the module, its Warrant spec, its committed
// v2 fixture directory and the Rust evidence.bindings that fixture's profile is checked against.
// bindings is optional: empty means the fixture is generated and verified without --bindings.
type warrantAdopter struct {
	module   string
	spec     string
	fixture  string
	bindings string
}

// warrantAdopterBindings lists every adopter's bindings file, in table order.
func warrantAdopterBindings() []string {
	var paths []string
	for _, adopter := range warrantAdopters {
		if adopter.bindings != "" {
			paths = append(paths, adopter.bindings)
		}
	}
	return paths
}

// warrantAdopterFixtures lists every adopter's fixture directory, in table order.
func warrantAdopterFixtures() []string {
	var paths []string
	for _, adopter := range warrantAdopters {
		paths = append(paths, adopter.fixture)
	}
	return paths
}

// warrantAdopterInputs lists, per adopter in table order, its spec, fixture directory and
// bindings: the declared inputs of the generator's --check line.
func warrantAdopterInputs() []string {
	var paths []string
	for _, adopter := range warrantAdopters {
		paths = append(paths, adopter.spec, adopter.fixture)
		if adopter.bindings != "" {
			paths = append(paths, adopter.bindings)
		}
	}
	return paths
}

// isWarrantOracleInput selects python/warrant-oracle when an adopter spec it
// parses, the v1 corpus it gates, the Rust bindings its verify-v2 lines read, or
// a file of a committed v2 fixture changes, or (S5b) a file of the conformance
// fixture, the v1 conformance checker or its test file. Exact files, plus each
// fixture directory by slash-delimited prefix (so ct-compare-warrant-v20 and
// warrant-corpus-conformance-v10 are not it).
func isWarrantOracleInput(changed string) bool {
	for _, path := range warrantOraclePaths {
		if changed == path {
			return true
		}
	}
	for _, path := range warrantOracleConformanceScripts {
		if changed == path {
			return true
		}
	}
	return isWarrantCorpusV2Fixture(changed) || isWarrantConformanceInput(changed)
}

// isWarrantCorpusV2Fixture reports whether a changed path is a file of a
// committed adopter v2 fixture directory (a warrantAdopters row).
//
//	code/specs/fixtures/ct-compare-warrant-v2/corpus.json         -> true
//	code/specs/fixtures/ct-compare-warrant-v2/chunks/eq_agrees.txt -> true
//	code/specs/fixtures/x25519-warrant-v2/corpus.json             -> true
//	code/specs/fixtures/ct-compare-warrant-v20/corpus.json        -> false
//	code/specs/fixtures/ct-compare-warrant-v2                     -> false (a directory, not a file)
func isWarrantCorpusV2Fixture(changed string) bool {
	for _, adopter := range warrantAdopters {
		if strings.HasPrefix(changed, adopter.fixture+"/") {
			return true
		}
	}
	return false
}

// isWarrantCorpusGenInput selects rust/warrant-corpus-gen, whose BUILD runs the
// generator's --check against each committed v2 fixture with its adopter's spec
// and bindings, and whose tests regenerate the oracle's accept-blind and omit-example
// (CV2-S10-1) fixtures reproduce the oracle's fixed-forms lowering dump (CV2-S10b) and the four tuple-forms dumps (CV2-S10t-2).
func isWarrantCorpusGenInput(changed string) bool {
	for _, adopter := range warrantAdopters {
		if changed == adopter.spec || (adopter.bindings != "" && changed == adopter.bindings) {
			return true
		}
	}
	return isWarrantCorpusV2Fixture(changed) ||
		strings.HasPrefix(changed, warrantAcceptBlindFixture+"/") ||
		strings.HasPrefix(changed, warrantFixedFormsFixture+"/") ||
		strings.HasPrefix(changed, warrantOmitExampleFixture+"/") ||
		strings.HasPrefix(changed, warrantTupleFormsFixture+"/") ||
		strings.HasPrefix(changed, warrantFixedEvalFixture+"/") ||
		strings.HasPrefix(changed, warrantOffByOneConsumedFixture+"/") ||
		strings.HasPrefix(changed, warrantScalarFaultsFixture+"/") ||
		strings.HasPrefix(changed, warrantDataFormsFixture+"/") ||
		strings.HasPrefix(changed, warrantDataEvalFixture+"/")
}

// isWarrantPythonLaneCorpusInput selects the Python runner package when the
// spec, corpus or registry its tests run changes. Exact paths only: a lookalike
// version of the fixture directory must not select it.
func isWarrantPythonLaneCorpusInput(changed string) bool {
	switch changed {
	case "code/specs/ct-compare.warrant",
		"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
		"code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
		"code/specs/fixtures/ct-compare-warrant-v1/consumers.json":
		return true
	}
	return false
}

// isWarrantConformanceInput reports whether a changed path is a file of the
// shared runner conformance fixture. A slash-delimited prefix, so a lookalike
// directory such as warrant-corpus-conformance-v10 is not selected.
func isWarrantConformanceInput(changed string) bool {
	return strings.HasPrefix(changed, warrantConformanceFixture+"/")
}

// isWarrantPythonRunnerInput selects python/warrant-corpus for the corpus
// inputs and the conformance fixture its tests run.
func isWarrantPythonRunnerInput(changed string) bool {
	return isWarrantPythonLaneCorpusInput(changed) || isWarrantConformanceInput(changed)
}

// isWarrantTypeScriptRunnerInput is the TypeScript counterpart.
func isWarrantTypeScriptRunnerInput(changed string) bool {
	return isWarrantTypeScriptLaneCorpusInput(changed) || isWarrantConformanceInput(changed)
}

// isWarrantGoRunnerInput is the Go counterpart: go/warrant-corpus runs the
// conformance fixture in its own tests too (VER04r R23).
func isWarrantGoRunnerInput(changed string) bool {
	return isWarrantGoLaneCorpusInput(changed) || isWarrantConformanceInput(changed)
}

// isWarrantPythonLanePilotInput selects python/ct-compare for the same files
// plus anything beneath the shared runner package, which the pilot installs
// as a sibling editable dev dependency.
func isWarrantPythonLanePilotInput(changed string) bool {
	return isWarrantPythonLaneCorpusInput(changed) ||
		strings.HasPrefix(changed, "code/packages/python/warrant-corpus/")
}

// isWarrantTypeScriptLaneCorpusInput selects the TypeScript runner package
// when the spec, corpus or registry its tests run changes. Exact paths only: a
// lookalike version of the fixture directory must not select it.
func isWarrantTypeScriptLaneCorpusInput(changed string) bool {
	return isWarrantPythonLaneCorpusInput(changed)
}

// isWarrantTypeScriptLanePilotInput selects typescript/ct-compare for the same
// files plus anything beneath the shared runner package.
func isWarrantTypeScriptLanePilotInput(changed string) bool {
	return isWarrantTypeScriptLaneCorpusInput(changed) ||
		strings.HasPrefix(changed, "code/packages/typescript/warrant-corpus/")
}

// isWarrantGoLaneCorpusInput selects the Go runner package when the spec, corpus
// or registry its tests run changes. Exact paths only: a lookalike version of the
// fixture directory must not select it.
func isWarrantGoLaneCorpusInput(changed string) bool {
	return isWarrantPythonLaneCorpusInput(changed)
}

// isWarrantGoLanePilotInput selects go/ct-compare for the same files plus
// anything beneath the shared runner package.
func isWarrantGoLanePilotInput(changed string) bool {
	return isWarrantGoLaneCorpusInput(changed) ||
		strings.HasPrefix(changed, "code/packages/go/warrant-corpus/")
}

// warrantDocumentGlob is exactly isWarrantDocument as a glob: the `?` keeps a
// bare ".warrant" out, and the suffix keeps ".warrant.draft" out.
const warrantDocumentGlob = "**/?*.warrant"

// warrantBitblastHardwarePaths is the directory of hardware Warrant documents that
// rust/warrant-bitblast's tests (differential, hostile, support/catalog) read from disk.
var warrantBitblastHardwarePaths = []string{"code/specs/hardware"}

// isWarrantBitblastHardwareInput reports whether a changed path is code/specs/hardware or
// beneath it. Raw Git paths only: a backslash or lookalike directory must not select it.
func isWarrantBitblastHardwareInput(changed string) bool {
	return isUnderExactInputTree(changed, warrantBitblastHardwarePaths[0])
}

// warrantMachineSpecPaths are the files rust/warrant-machine reads from outside its
// package directory: the Ingot-4 claim and receipt it re-derives, and the one corpus
// fixture its unit and integration tests embed with include_str!.
var warrantMachineSpecPaths = []string{
	"code/specs/fixtures/warrant-profile-machine-check-v1/pos-refines-two-clock.warrant",
	"code/specs/hardware/ingot4-isa.receipt",
	"code/specs/hardware/ingot4-isa.warrant",
}

// isWarrantMachineSpecInput reports whether a changed path is one of those files.
func isWarrantMachineSpecInput(changed string) bool {
	return slices.Contains(warrantMachineSpecPaths, changed)
}

// The rows below cover Rust crates that embed a file under code/specs with
// include_str!. The file is outside the crate and is no Cargo edge, so nothing
// else selects the crate when only that file changes.

// ingot4GoldenPaths is the golden program corpus (Intel HEX images and expected
// traces) rust/ingot4-isa's lockstep test and rust/cpu-lockstep's integration test read.
var ingot4GoldenPaths = []string{"code/specs/data/ingot4/golden"}

func isIngot4GoldenInput(changed string) bool {
	return isUnderExactInputTree(changed, ingot4GoldenPaths[0])
}

// vosHardwareRefusalPaths is the document vos-link and vos-model-sat embed to
// check that their lanes refuse the hardware profile.
var vosHardwareRefusalPaths = []string{"code/specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant"}

func isVosHardwareRefusalInput(changed string) bool {
	return slices.Contains(vosHardwareRefusalPaths, changed)
}

// vosLinkSpecReadPaths are the documents vos-link's tests read at run time.
var vosLinkSpecReadPaths = []string{
	"code/specs/VOS04-component-catalogue.md",
	"code/specs/VOS31-host-model-sat.md",
	"code/specs/vos-sched-fp-bitmap.warrant",
	"code/specs/vos-sched-rr.warrant",
}

var vosModelSatSpecReadPaths = []string{"code/specs/VOS30-proof-route-and-capacity.md"}

func isVosModelSatSpecInput(changed string) bool {
	return isVosHardwareRefusalInput(changed) || slices.Contains(vosModelSatSpecReadPaths, changed)
}

var testBootstrapRustCorpusPaths = []string{
	"code/specs/fixtures/fuzz-v1/cases.tfv",
	"code/specs/fixtures/pbt-v1/cases.tfv",
}

func isTestBootstrapRustCorpusInput(changed string) bool {
	return slices.Contains(testBootstrapRustCorpusPaths, changed)
}

var twigTypeCheckerWarrantPaths = []string{
	"code/specs/twig-refinement-branch-consequence.warrant",
	"code/specs/twig-return-admission.warrant",
}

func isTwigTypeCheckerWarrantInput(changed string) bool {
	return slices.Contains(twigTypeCheckerWarrantPaths, changed)
}

// warrantCorpusGenEmbeddedPaths are the files rust/warrant-corpus-gen's tests embed
// that warrantCorpusGenPaths (its --check and reproduced fixtures) does not list.
var warrantCorpusGenEmbeddedPaths = []string{
	"code/specs/VER04r-warrant-corpus-v2.md",
	"code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
	"code/specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant",
	"code/specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant",
	"code/specs/hash-functions.warrant",
	"code/specs/vos-sched-any.warrant",
	"code/specs/vos-sched-fp-bitmap.warrant",
	"code/specs/zeroize.warrant",
}

func isWarrantCorpusGenEmbeddedInput(changed string) bool {
	return slices.Contains(warrantCorpusGenEmbeddedPaths, changed)
}

var warrantIRHashFunctionsPaths = []string{"code/specs/hash-functions.warrant"}

func isWarrantIRHashFunctionsInput(changed string) bool {
	return slices.Contains(warrantIRHashFunctionsPaths, changed)
}

// specInputRow declares a Rust crate's reads of code/specs/: trees are
// directories the crate reads as a whole, files are exact paths. Neither is a
// Cargo edge, so without the row an edit to one selects nothing.
func specInputRow(name, inputs string, trees []string, files ...string) repositoryInputConsumer {
	paths := append(append([]string(nil), trees...), files...)
	return repositoryInputConsumer{
		name:     name,
		language: "rust",
		inputs:   inputs,
		matches: func(changed string) bool {
			return slices.Contains(files, changed) ||
				slices.ContainsFunc(trees, func(root string) bool { return isUnderExactInputTree(changed, root) })
		},
		paths:     paths,
		treePaths: trees,
	}
}

// isWarrantDocument reports whether a changed path is a Warrant document, in
// any directory. rust/warrant-grammar's v0_compat test parses and checks every
// .warrant file in the repository, so adding or editing one anywhere must run
// it; otherwise an invalid document lands on main unchecked and fails a later,
// unrelated PR that does rebuild warrant-grammar. Drafts are not documents.
//
//	code/specs/foo.warrant                     → true
//	code/packages/python/x/x.warrant           → true
//	code/specs/foo.warrant.draft, .warrant.bak → false
//	code/specs/.warrant, code/specs/foo.Warrant → false
//	code\specs\foo.warrant  (not a Git path)   → false
func isWarrantDocument(changed string) bool {
	if strings.Contains(changed, "\\") {
		return false
	}
	base := path.Base(changed)
	return strings.HasSuffix(base, ".warrant") && len(base) > len(".warrant")
}

// Canonical inputs live outside the Rust artifact package. Exact file paths
// and slash-delimited prefixes avoid selecting lookalike versions/directories.
// Validator-test edits select the consumer too: its BUILD runs those tests.
func isWarrantGrammarInput(changed string) bool {
	return isWarrantDocument(changed) || isWarrantGrammarReaderPath(changed) ||
		slices.Contains(warrantGrammarBoardVMCompatPaths, changed) ||
		// ANY path at or under the contracts directory, not only documents: a
		// committed symlink has no ".warrant" suffix, and the test that refuses
		// it has to run on the PR that adds it.
		isUnderExactInputTree(changed, warrantContractsDir) ||
		strings.HasPrefix(changed, "code/grammars/warrant/") ||
		strings.HasPrefix(changed, "code/specs/fixtures/warrant-syntax-v1/") ||
		strings.HasPrefix(changed, "code/specs/fixtures/warrant-syntax-v2/") ||
		// ADL-001a: the profile-header and `realizes` diagnostics corpus that
		// tests/profile_algorithm.rs reads from disk.
		strings.HasPrefix(changed, "code/specs/fixtures/warrant-profile-algorithm-v1/") ||
		// VER04y: tests/machine_checker.rs reads every entry of this corpus.
		strings.HasPrefix(changed, "code/specs/fixtures/warrant-profile-machine-check-v1/") ||
		// WX-E: the pinned vector tables the package's tests load (the pin in
		// the .warrant document fails closed when these bytes change).
		strings.HasPrefix(changed, "code/specs/fixtures/warrant-vectors-synthetic-v1/") ||
		changed == "code/scripts/warrant_syntax_corpus.py" ||
		changed == "code/scripts/tests/test_warrant_syntax_corpus.py" ||
		changed == "code/scripts/warrant_negctl.py" ||
		changed == "code/scripts/tests/test_warrant_negctl.py" ||
		changed == "code/scripts/ver04p_domain_witnesses.py" ||
		changed == "code/scripts/tests/test_ver04p_domain_witnesses.py" ||
		changed == "code/scripts/tfv.py" ||
		changed == "code/specs/ct-compare.warrant" ||
		changed == "code/specs/fixtures/ct-compare-warrant-v1/cases.tfv" ||
		changed == "code/specs/fixtures/ct-compare-warrant-v1/corpus.json" ||
		changed == "code/specs/fixtures/ct-compare-warrant-v1/consumers.json" ||
		changed == "code/specs/fixtures/ct-compare-warrant-v1/consumers.schema.json" ||
		changed == "code/specs/fixtures/board-vm-crc16-v1/crc16-singletons.tfv" ||
		changed == "code/packages/rust/board-vm-protocol/tests/generated/tables/crc16_singletons.tfv" ||
		changed == "code/specs/VER04-warrant-language.md" ||
		changed == "code/specs/VER04a-warrant-source-admission.md" ||
		changed == "code/specs/VER04p-warrant-floats.md" ||
		changed == "code/specs/VER04w-warrant-bits.md" ||
		isVosD174Input(changed)
}

// isVosD174Input selects the single D174 bitmap pilot and its executable
// supervisor/process/lease test suite. It intentionally names only the closed
// helper list above; no other VOS implementation consumes this pilot.
func isVosD174Input(changed string) bool {
	for _, path := range vosD174Paths {
		if changed == path {
			return true
		}
	}
	return false
}

// These Perl packages load Rust cdylibs and share a helper outside their own
// roots. Editing only the helper or bridge must still exercise the real XS
// consumers, rather than produce an empty incremental build plan.
func isNativePerlBuildInput(changed string) bool {
	switch changed {
	case "code/scripts/check-perl-extension-windows.ps1",
		"code/packages/rust/perl-bridge/Cargo.toml",
		"code/packages/rust/perl-bridge/build.rs":
		return true
	}
	return strings.HasPrefix(changed, "code/packages/rust/perl-bridge/src/")
}

// CT01 is embedded in an L0 test, so edits outside the crate must still run it.
// Exact reference paths and the slash-delimited fixture prefix exclude other
// versions, path lookalikes and unrelated scripts. Missing consumers fail closed.
func isCtCompareInput(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/ct-compare-v1/") ||
		changed == "code/scripts/ct_compare_tfv.py" ||
		changed == "code/scripts/ct_compare_conformance.py" ||
		changed == "code/scripts/tfv.py"
}

// isIngot8IsaTableInput reports whether a changed path is one of the two files
// rust/ingot8-isa-table-check embeds. Exact paths only: no lookalike file.
func isIngot8IsaTableInput(changed string) bool {
	return slices.Contains(ingot8IsaTableInputPaths, changed)
}

// isPifGrammarInput reports whether a changed path is one rust/pif-grammar
// embeds (slash-delimited prefix: no lookalike directory).
//
//	code/grammars/pif/pif.tokens                    → true
//	code/specs/VER32-proof-interchange-format.md    → true
//	code/grammars/pifx/pif.tokens                   → false
func isPifGrammarInput(changed string) bool {
	return strings.HasPrefix(changed, "code/grammars/pif/") ||
		changed == "code/specs/VER32-proof-interchange-format.md"
}

// isAdlPreludePifInput reports the exact external PIF fixtures read by the
// adl-prelude package's tests. The prefix directory is intentionally not a
// consumer: unrelated PIF data must not rebuild this package.
func isAdlPreludePifInput(changed string) bool {
	for _, input := range adlPreludePifPaths {
		if changed == input {
			return true
		}
	}
	return false
}

// isVosGrammarInput reports whether a changed path is in a VOS grammar pair
// that vos-manifest embeds (slash-delimited prefixes: no lookalike directory).
//
//	code/grammars/vos_contract/vos_contract.tokens → true
//	code/grammars/vos_contract2/x                  → false
func isVosGrammarInput(changed string) bool {
	return strings.HasPrefix(changed, "code/grammars/vos_contract/") ||
		strings.HasPrefix(changed, "code/grammars/vos_document/")
}

// isVosPublishInput reports whether a changed path is a file `vos-link check-publish` reads: the
// `Cargo.toml` or `vos.toml` of a DIRECT child named `vos-*` of `code/packages/rust` or
// `code/programs/rust` (VOS-D104).  The sweep does not recurse, so neither does this.
//
//	code/packages/rust/vos-manifest/Cargo.toml        → true
//	code/programs/rust/vos-capacity-probe/vos.toml    → true
//	code/packages/rust/vos-manifest/src/Cargo.toml    → false (nested)
//	code/packages/rust/vosx/Cargo.toml                → false
//	code/packages/python/vos-a/Cargo.toml             → false
func isVosPublishInput(changed string) bool {
	parts := strings.Split(changed, "/")
	return len(parts) == 5 &&
		parts[0] == "code" &&
		(parts[1] == "packages" || parts[1] == "programs") &&
		parts[2] == "rust" &&
		strings.HasPrefix(parts[3], "vos-") &&
		(parts[4] == "Cargo.toml" || parts[4] == "vos.toml")
}

// isVosToolInput reports whether a changed path is a source of a tool that a VOS
// implementation's BUILD runs outside Cargo (VOS-D066): a file from vosToolPaths,
// one of the exact vosToolFiles, or one of the two vos_* grammars.
//
//	code/programs/rust/vos-link/src/check.rs   → true
//	code/packages/rust/vos-manifest-x/src/a.rs → false
func isVosToolInput(changed string) bool {
	for _, d := range vosToolPaths {
		if strings.HasPrefix(changed, d+"/") {
			return true
		}
	}
	return false
}

func isVosToolFileInput(changed string) bool {
	for _, file := range vosToolFiles {
		if changed == file {
			return true
		}
	}
	return false
}

// vosImplementationRow is the row of one VOS implementation crate (`code/packages/rust/<crate>`,
// kind production, reference or any).  It selects the crate when a VOS tool changes
// (isVosToolInput) and when ITS generated document `code/specs/<crate>.warrant` changes: that
// file lives outside the package, so without the row a PR that edits only the document (say,
// weakens a claim) selects nothing and `check-doc` and `gen_evidence --check` never run
// (VOS02 D-GD3: the document name is exactly the crate name).
func vosImplementationRow(crate string) repositoryInputConsumer {
	doc := "code/specs/" + crate + ".warrant"
	paths := append([]string{doc}, vosToolPaths...)
	inputs := "its generated document " + doc + " and the VOS tools its BUILD runs outside Cargo (vos-link check-doc, vos-shape-check, the evidence generator, and the capability analyzer)"
	if vosNegctlImplementationCrates[crate] {
		paths = append(paths, vosToolFiles...)
		inputs += " plus the shared warrant_negctl.py sabotage helper"
	}
	if crate == "vos-sched-fp-bitmap" {
		for _, path := range vosD174Paths {
			if !slices.Contains(paths, path) {
				paths = append(paths, path)
			}
		}
		inputs += " and its D174 native harness supervisor/process/lease helpers and tests"
	}
	return repositoryInputConsumer{
		name:     "rust/" + crate,
		language: "rust",
		inputs:   inputs,
		matches: func(changed string) bool {
			return changed == doc || isVosToolInput(changed) || (vosNegctlImplementationCrates[crate] && isVosToolFileInput(changed)) ||
				(crate == "vos-sched-fp-bitmap" && isVosD174Input(changed))
		},
		paths: paths,
	}
}

// rustEvidenceBindingsGlob is exactly isRustEvidenceBindings as a glob.
const rustEvidenceBindingsGlob = "code/packages/rust/*/evidence.bindings"

// isRustEvidenceBindings reports whether a changed path is `code/packages/rust/<dir>/evidence.bindings`:
// one directory segment (no nesting, no `..`, no backslash), the exact file name.
func isRustEvidenceBindings(changed string) bool {
	parts := strings.Split(changed, "/")
	return len(parts) == 5 &&
		parts[0] == "code" && parts[1] == "packages" && parts[2] == "rust" &&
		parts[3] != "" && parts[3] != "." && parts[3] != ".." && !strings.Contains(parts[3], `\`) &&
		parts[4] == "evidence.bindings"
}

// warrantEvidenceInputsPrefix starts the inputs text of every warrantEvidenceRow row; the
// coverage test recognises those rows by it.
const warrantEvidenceInputsPrefix = "its Warrant spec "

// warrantEvidenceRow is the row of one non-VOS Rust crate whose BUILD runs
// `cargo run -p coding_adventures_warrant_grammar --example gen_evidence -- --check <crate>`
// (CV2-F13).  Its Warrant document lives outside the package, so without the row a PR that
// edits only the document (weakens a claim, say) selects the generator, the oracle and the
// grammar crate but not the crate whose BUILD checks its committed evidence against it: the
// check then runs first in some unrelated later PR.  The VOS crates (vosImplementationRow)
// already carry the same rule.  TestWarrantEvidenceRowsCoverEveryEvidenceCrate pins the rows
// to the BUILD and evidence.bindings files of the checkout.
//
// The row written here is unbound: it watches both legal documents of the crate.  Selection
// and the Kiln export narrow it to the one on the `spec` line of the crate's
// evidence.bindings (bindWarrantEvidenceRows, warrant_evidence_rows.go).
//
//	code/specs/lzw.warrant                → rust/lzw
//	code/specs/contracts/lzw/lzw.warrant  → rust/lzw
//	code/specs/lzw.warrant.draft          → nothing
//	code/specs/lzw2.warrant               → nothing (a lookalike name)
func warrantEvidenceRow(crate string) repositoryInputConsumer {
	return warrantEvidenceRowFor(crate, warrantSpecCandidates(crate)...)
}

// warrantEvidenceRowFor is the evidence row of crate watching exactly the given documents.
func warrantEvidenceRowFor(crate string, specs ...string) repositoryInputConsumer {
	return repositoryInputConsumer{
		name:     "rust/" + crate,
		language: "rust",
		inputs:   warrantEvidenceInputsPrefix + strings.Join(specs, " or ") + ", which its BUILD checks the committed evidence against (gen_evidence --check, CV2-F13)",
		matches:  func(changed string) bool { return slices.Contains(specs, changed) },
		paths:    specs,
	}
}

// logicGatesBasicPaths are the exact files (and the one fixture directory) the Rust
// logic-gates BUILD checks outside its own package directory with
// code/scripts/logic_gates_basic_drift.py (LG02 section 4.3, LGE-S1b).
var logicGatesBasicPaths = []string{
	"code/specs/logic-gates.warrant",
	"code/specs/logic-gates-basic.warrant",
	"code/specs/fixtures/logic-gates-basic-warrant-v2",
	"code/scripts/logic_gates_basic_drift.py",
	"code/scripts/tests/test_logic_gates_basic_drift.py",
}

// logicGatesBasicFixtureDir is the one directory of logicGatesBasicPaths whose every file counts.
const logicGatesBasicFixtureDir = "code/specs/fixtures/logic-gates-basic-warrant-v2"

// isLogicGatesBasicInput reports whether a changed path is an input of the basic-gates drift
// guard: an exact file, or a file beneath the fixture directory (no `..`, `.` or empty segment, no
// backslash, no lookalike directory name).
//
//	code/specs/logic-gates-basic.warrant                              → true
//	code/specs/logic-gates-basic.warrant.draft                        → false
//	code/specs/logic-gates-basic2.warrant                             → false
//	code/specs/fixtures/logic-gates-basic-warrant-v2/corpus.json      → true
//	code/specs/fixtures/logic-gates-basic-warrant-v2x/corpus.json     → false
func isLogicGatesBasicInput(changed string) bool {
	for _, p := range logicGatesBasicPaths {
		if p != logicGatesBasicFixtureDir && changed == p {
			return true
		}
	}
	rest, ok := strings.CutPrefix(changed, logicGatesBasicFixtureDir+"/")
	if !ok || strings.Contains(changed, `\`) {
		return false
	}
	for _, seg := range strings.Split(rest, "/") {
		if seg == "" || seg == "." || seg == ".." {
			return false
		}
	}
	return true
}

// logicGatesBasicRow selects rust/logic-gates when the basic-gates Warrant document, its fixture
// or its drift script (or the script's tests) changes: they live under code/specs and
// code/scripts, outside the package, and without the row the guard could be skipped in the very PR
// that breaks it.  TestLogicGatesBasicRowIsPinnedToTheBuildLine pins it to the BUILD files.
func logicGatesBasicRow() repositoryInputConsumer {
	return repositoryInputConsumer{
		name:      "rust/logic-gates",
		language:  "rust",
		inputs:    "the basic-gates Warrant document, its fixture and the drift guard its BUILD runs (LG02 4.3)",
		matches:   isLogicGatesBasicInput,
		paths:     append([]string{}, logicGatesBasicPaths...),
		treePaths: []string{logicGatesBasicFixtureDir},
	}
}

// isVosContractInput reports whether a changed path selects a VOS contract crate: a source of
// a VOS tool (isVosToolInput) or of the model-SAT lane (vosContractSatPaths, VOS-040c).
//
//	code/packages/rust/cdcl-sat/src/lib.rs  → true  (contract rows only)
//	code/packages/rust/cdcl-sat-x/src/a.rs  → false
func isVosContractInput(changed string) bool {
	if isVosToolInput(changed) {
		return true
	}
	for _, d := range vosContractSatPaths {
		if strings.HasPrefix(changed, d+"/") {
			return true
		}
	}
	return false
}

// vosContractRow is the row of one VOS contract crate (`code/packages/rust/<crate>`, kind
// contract, VOS-039b-1).  Its BUILD runs `vos-link check-contract` and `check-component` outside
// Cargo (the generated Rust of the contract crate does not depend on them), so a change to a VOS
// tool or grammar must select it.  A contract has no generated document of its own (the
// implementations embed its parts), so unlike vosImplementationRow nothing under code/specs
// selects it; its own files select it through the package path.
func vosContractRow(crate string) repositoryInputConsumer {
	return repositoryInputConsumer{
		name:     "rust/" + crate,
		language: "rust",
		inputs:   "the VOS tools its BUILD runs outside Cargo (vos-link check-contract, vos-link check-component, vos-shape-check, the capability analyzer) and the host model-SAT lane (vos-model-sat with bit-blaster, cdcl-sat and drat-check; VOS-040c)",
		matches:  isVosContractInput,
		paths:    append(append([]string{}, vosToolPaths...), vosContractSatPaths...),
	}
}

// isVosCapacityProbeInput reports whether a changed path is one of the exact files the
// capacity probe checks outside its Cargo edges (VOS-028b): no prefix, no lookalike.
//
//	code/specs/data/vos30-capacity-results.json   → true
//	code/specs/data/vos30-capacity-results.json.x → false
//	code/specs/VOS30-proof-route-and-capacity.md  → true
func isVosCapacityProbeInput(changed string) bool {
	for _, p := range vosCapacityProbePaths {
		if changed == p {
			return true
		}
	}
	return false
}

// isVosShapeGrammarInput reports whether a changed path is one of the two Rust
// token grammars vos-shape-check embeds.
func isVosShapeGrammarInput(changed string) bool {
	return changed == "code/grammars/rust/rust1.97.0-e2021.tokens" ||
		changed == "code/grammars/rust/rust1.97.0-e2024.tokens"
}

// isCtCompareCorpus selects the CT01 lanes whose tests read cases.json directly
// (or, for OCaml, compare a vendored copy with it). They do not read the TFV
// projection or the Python scripts, so only the exact corpus file selects them.
//
//	code/specs/fixtures/ct-compare-v1/cases.json   → true
//	code/specs/fixtures/ct-compare-v1/cases.tfv    → false (Rust L0 transport only)
//	code/specs/fixtures/ct-compare-v10/cases.json  → false
func isCtCompareCorpus(changed string) bool {
	return changed == "code/specs/fixtures/ct-compare-v1/cases.json"
}

// isPbtV1Corpus reports whether a changed path is inside the pbt-v1 corpus
// directory (cases.json and the generated cases.tfv).
//
//	code/specs/fixtures/pbt-v1/cases.json   → true
//	code/specs/fixtures/pbt-v1/cases.tfv    → true
//	code/specs/fixtures/pbt-v10/cases.json  → false
//	code/specs/fixtures/rng-v1/cases.json   → false
func isPbtV1Corpus(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/pbt-v1/")
}

// isPbtInput reports whether a changed path is the pbt corpus or one of the
// files that validates it. The python/test-bootstrap BUILD runs the validator
// and its falsification tests, so each of these must select that package:
//
//	code/specs/fixtures/pbt-v1/cases.json            → true
//	code/scripts/pbt_conformance.py                  → true
//	code/scripts/tests/test_pbt_conformance.py       → true
//	code/scripts/tfv.py                              → true
//	code/scripts/pbt_conformance.py.bak              → false (exact filenames)
func isPbtInput(changed string) bool {
	return isPbtV1Corpus(changed) ||
		changed == "code/scripts/pbt_conformance.py" ||
		changed == "code/scripts/tests/test_pbt_conformance.py" ||
		changed == "code/scripts/tfv.py"
}

// isFuzzV1Corpus reports whether a changed path is inside the fuzz-v1 corpus
// directory (cases.json and the generated cases.tfv).
//
//	code/specs/fixtures/fuzz-v1/cases.json   → true
//	code/specs/fixtures/fuzz-v1/cases.tfv    → true
//	code/specs/fixtures/fuzz-v10/cases.json  → false
//	code/specs/fixtures/pbt-v1/cases.json    → false
func isFuzzV1Corpus(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/fuzz-v1/")
}

// Dart's package-local tests decode cases.json directly. Keep these readers
// exact so TFV projections and neighboring files do not broaden their edges.
func isDartPbtV1Cases(changed string) bool {
	return changed == dartPbtV1CasesPath
}

func isDartFuzzV1Cases(changed string) bool {
	return changed == dartFuzzV1CasesPath
}

// isTestBootstrapInput reports whether a changed path is one the bootstrap
// harness's BUILD reads: its self-corpus (embedded with include_str!, so a
// corpus edit changes the test binary) or the stdlib reference that
// re-derives the corpus and generates cases.tfv.
//
//	code/specs/fixtures/test-bootstrap-v1/cases.json     → true
//	code/specs/fixtures/test-bootstrap-v1/cases.tfv      → true
//	code/scripts/tfv.py                                  → true
//	code/scripts/bootstrap_harness_conformance.py        → true
//	code/specs/fixtures/test-bootstrap-v10/cases.json    → false
//	code/specs/fixtures/ct-compare-v1/cases.json         → false
//	code/scripts/tests/test_bootstrap_harness_conformance.py → false
func isTestBootstrapInput(changed string) bool {
	switch changed {
	case "code/scripts/tfv.py", "code/scripts/bootstrap_harness_conformance.py":
		return true
	}
	return strings.HasPrefix(changed, "code/specs/fixtures/test-bootstrap-v1/")
}

// isGoFuzzReferenceVectors reports whether a changed path is the Go fuzz engine's
// generated reference-vector table (exact path; its neighbours are not inputs):
//
//	code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go → true
//	code/packages/go/test-bootstrap/fuzz/mutate_test.go           → false
func isGoFuzzReferenceVectors(changed string) bool {
	return changed == "code/packages/go/test-bootstrap/fuzz/reference_vectors_test.go"
}

// isKilnToolchainPinInput reports whether a changed path is one of the pin
// sources Kiln's toolchains.json must agree with.
func isKilnToolchainPinInput(changed string) bool {
	switch changed {
	case "mise.toml", "code/specs/data/toolchain-pins.json", ".github/workflows/ci.yml":
		return true
	}
	return false
}

// isLandingPortfolioStats reports whether a changed path is the statistics
// file the landing page renders its evidence strip from.
func isLandingPortfolioStats(changed string) bool {
	return changed == "code/sites/data/portfolio-stats.json"
}

// isRngCorpus reports whether a changed path is in the shared rng corpus,
// which every rng lane's tests read (Rust embeds it with include_str!).
//
//	code/specs/fixtures/rng-v1/cases.json     → true
//	code/specs/fixtures/rng-v10/cases.json    → false
//	code/specs/rng.md                         → false (prose; the corpus pins behaviour)
func isRngCorpus(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/rng-v1/")
}

// isRngInput reports whether a changed path is the rng corpus or one of the
// files that validates it. The python/rng BUILD runs the validator and its
// falsification tests, so each of these must select that package alone:
//
//	code/specs/fixtures/rng-v1/cases.json            → true
//	code/scripts/rng_conformance.py                  → true
//	code/scripts/tests/test_rng_conformance.py       → true
//	code/scripts/rng_conformance.py.bak              → false (exact filenames)
func isRngInput(changed string) bool {
	return isRngCorpus(changed) ||
		changed == "code/scripts/rng_conformance.py" ||
		changed == "code/scripts/tests/test_rng_conformance.py"
}

// isNetworkSimulationFixture selects only the three canonical NETSIM-001
// fixtures. Keep this file-exact so edits to docs, new fixtures, and adjacent
// version directories do not silently widen the Python reader relation.
func isNetworkSimulationFixture(changed string) bool {
	for _, input := range networkSimulationFixturePaths {
		if changed == input {
			return true
		}
	}
	return false
}

// isFixedPointInput selects only the exact repository-owned inputs consumed by
// the Rust fixed-point package. Nearby versions and lookalikes remain unselected.
func isFixedPointInput(changed string) bool {
	for _, input := range fixedPointInputPaths {
		if changed == input {
			return true
		}
	}
	return false
}

// isGameClockInput selects the exact repository-owned files hashed for the
// Rust GAME10 consumer. The corpus consumer below retains its narrower reader
// relation; nearby versions and lookalikes do not select this package.
func isGameClockInput(changed string) bool {
	for _, input := range gameClockInputPaths {
		if changed == input {
			return true
		}
	}
	return false
}

// isGameClockCorpusInput selects only the shared GAME10 v1 vectors. The
// TypeScript consumer intentionally does not read or execute the Warrant spec.
func isGameClockCorpusInput(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/game-clock-v1/")
}

// isGameInputFrameV1 selects only files inside GAME's exact v1 vector directory.
// Neighboring versions, directory-only paths, and similarly named fixtures do not select it.
func isGameInputFrameV1(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/game-input-frame-v1/")
}

func isTypeScriptGameInputFrameInput(changed string) bool {
	for _, input := range typescriptGameInputFrameInputs {
		if changed == input {
			return true
		}
	}
	return false
}

// The DB media packages read one exact shared vector each. Keep the predicates
// file-exact so sibling devices and similarly named vectors stay independent.
func isNANDFlashFixture(changed string) bool {
	return changed == nandFlashFixturePath
}

func isNANDPageProgramCutsFixture(changed string) bool {
	return changed == nandPageProgramCutsFixturePath
}

func isNANDBlockEraseCutsFixture(changed string) bool {
	return changed == nandBlockEraseCutsFixturePath
}

func isHDDSimulatorFixture(changed string) bool {
	return changed == hddSimulatorFixturePath
}

func isHDDWriteCrashCutsFixture(changed string) bool {
	return changed == hddWriteCrashCutsFixturePath
}

func isNANDReadFaultScheduleFixture(changed string) bool {
	return changed == nandReadFaultScheduleFixturePath
}

func isNANDFactoryBadBlocksFixture(changed string) bool {
	return changed == nandFactoryBadBlocksFixturePath
}

func isFTLEraseBudgetFixture(changed string) bool {
	return changed == ftlEraseBudgetFixturePath
}

func isFTLAllocationRetirementFixture(changed string) bool {
	return changed == ftlAllocationRetirementFixturePath || isNANDFactoryBadBlocksFixture(changed)
}

func isFTLPageMapFixture(changed string) bool {
	return changed == ftlPageMapFixturePath || changed == ftlPageReclamationFixturePath
}

func isFTLEraseVictimFixture(changed string) bool {
	return changed == ftlEraseVictimFixturePath || changed == ftlCopyAwareVictimFixturePath
}

func isFTLEvacuationPlanFixture(changed string) bool {
	return changed == ftlEvacuationPlanFixturePath || changed == ftlRetirementDrainPlanFixturePath
}

func isFTLNANDRelocationFixture(changed string) bool {
	return changed == ftlNANDRelocationFixturePath ||
		changed == ftlBlockReclamationFixturePath ||
		changed == ftlLivePageCopyFixturePath ||
		changed == ftlEvacuationFixturePath
}

// isWarrantLayoutFixture selects the VER04z shared source/layout fixtures.
// Both readers check them: rust/programs/warrant-layout-dump regenerates
// expected.json from the inputs with the Rust reader, and go/warrant-syntax
// compares its own reading against that file.
func isWarrantLayoutFixture(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/warrant-layout-v1/")
}

// isBiquadSosFixture selects files in the versioned shared DSP fixture while
// excluding adjacent lookalike versions.
func isBiquadSosFixture(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/biquad-sos-v1/")
}

// isFenwickTreeContractInput selects only the shared DT06 contract and v1
// fixture, excluding neighboring versions and lookalike paths.
func isFenwickTreeContractInput(changed string) bool {
	if path.Clean(changed) != changed {
		return false
	}
	return changed == "code/specs/DT06-fenwick-tree.md" ||
		strings.HasPrefix(changed, "code/specs/fixtures/fenwick-tree-v1/")
}

// isDt17HashFunctionsInput selects the two exact shared contracts and the
// versioned v1 fixture tree, excluding neighboring spec and fixture names.
func isDt17HashFunctionsInput(changed string) bool {
	if path.Clean(changed) != changed {
		return false
	}
	return changed == "code/specs/DT17-hash-functions.md" ||
		changed == "code/specs/DT17b-hash-functions-dart-profile.md" ||
		strings.HasPrefix(changed, "code/specs/fixtures/hash-functions-v1/")
}

// isTrigReferenceCorpus reports whether a changed path is a file of the shared
// TRIG-REF-1 conformance corpus. A slash-delimited prefix, so a lookalike
// directory such as trig-reference-v10 is not selected.
func isTrigReferenceCorpus(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/trig-reference-v1/")
}

// isTrigReferenceInput reports whether a changed path is the TRIG-REF-1 corpus or
// one of the files that generates and validates it. The python/trig BUILD runs the
// generator's --check, so each of these must select that package:
//
//	code/specs/fixtures/trig-reference-v1/edge.tsv            → true
//	code/scripts/generate_trig_reference_fixture.py           → true
//	code/scripts/trig_reference_xcheck/xcheck.c               → true
//	code/scripts/trig_ref_exact.py                            → true
//	code/scripts/generate_trig_reference_fixture.py.bak       → false (exact filenames)
func isTrigReferenceInput(changed string) bool {
	if isTrigReferenceCorpus(changed) {
		return true
	}
	switch changed {
	case "code/scripts/generate_trig_reference_fixture.py",
		"code/scripts/generate_trig_reference_dart_fixtures.py",
		"code/scripts/trig_ref_exact.py",
		"code/scripts/trig_ref_softfloat.py",
		"code/scripts/tests/test_trig_reference_fixture.py",
		"code/scripts/tests/test_trig_reference_dart_fixtures.py":
		return true
	}
	return strings.HasPrefix(changed, "code/scripts/trig_reference_xcheck/")
}

// isHamurabiCorpus reports whether a changed path is in the shared hamurabi corpus,
// which the hamurabi package tests read.
//
//	code/specs/fixtures/hamurabi-v1/cases.json  → true
//	code/specs/fixtures/hamurabi-v10/cases.json → false
func isHamurabiCorpus(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/hamurabi-v1/")
}

// isLunarLanderCorpus reports whether a changed path is in the shared lunar lander corpus.
func isLunarLanderCorpus(changed string) bool {
	return strings.HasPrefix(changed, "code/specs/fixtures/lunar-lander-v1/")
}

// isMosaicRepositorySource reports whether a changed path is one the Mosaic
// repository guards walk: any mosaic-package.toml, or any .mil (interface),
// .mll (layout) or .msl (style) source, anywhere under code/ — packages,
// programs, and the fixture packages inside Rust emitter crates alike.
//
//	code/packages/mosaic/mosaic-pkg-toolkit/mosaic-package.toml   → true
//	code/programs/mosaic/task-app/src/TaskApp.mll                 → true
//	code/packages/rust/mosaic-emit-qt/fixtures/x/src/Grid.msl     → true
//	code/packages/mosaic/mosaic-pkg-toolkit/README.md             → false
//	code/x/mosaic-package.toml.bak, code/x/a.mill, docs/a.mil     → false
//	code\packages\mosaic\x\A.mil  (not a Git path)                → false
func isMosaicRepositorySource(changed string) bool {
	if !strings.HasPrefix(changed, "code/") || strings.Contains(changed, "\\") {
		return false
	}
	base := path.Base(changed)
	if base == "mosaic-package.toml" {
		return true
	}
	switch ext := path.Ext(base); ext {
	case ".mil", ".mll", ".msl":
		return len(base) > len(ext)
	default:
		return false
	}
}

// repositoryInputConsumersForChange returns the consumers selected by
// changedFiles, honoring a single-language invocation. It returns nil for a
// nil change list (no Git diff: the caller is in fallback or force mode) and
// an error when a selected consumer is missing from packages.
//
// It uses the table as written, so Warrant evidence rows are unbound. The
// program itself calls repositoryInputConsumersForCheckout.
func repositoryInputConsumersForChange(
	changedFiles []string,
	packages []discovery.Package,
	language string,
) (map[string]bool, error) {
	return selectRepositoryInputConsumers(repositoryInputConsumers, changedFiles, packages, language)
}

// repositoryInputConsumersForCheckout is repositoryInputConsumersForChange
// with every Warrant evidence row bound, through read, to the document its
// crate's evidence.bindings names.
func repositoryInputConsumersForCheckout(
	read repositoryReader,
	changedFiles []string,
	packages []discovery.Package,
	language string,
) (map[string]bool, error) {
	if changedFiles == nil {
		return nil, nil
	}
	consumers, err := bindWarrantEvidenceRows(repositoryInputConsumers, read)
	if err != nil {
		return nil, err
	}
	return selectRepositoryInputConsumers(consumers, changedFiles, packages, language)
}

// selectRepositoryInputConsumers applies one consumer table to a change list.
func selectRepositoryInputConsumers(
	consumers []repositoryInputConsumer,
	changedFiles []string,
	packages []discovery.Package,
	language string,
) (map[string]bool, error) {
	if changedFiles == nil {
		return nil, nil
	}
	selected := make(map[string]bool)
	for _, consumer := range consumers {
		if language != "all" && language != consumer.language {
			continue
		}
		hit := false
		for _, changed := range changedFiles {
			if consumer.matches(changed) {
				hit = true
				break
			}
		}
		if !hit {
			continue
		}
		found := false
		for _, pkg := range packages {
			if pkg.Name == consumer.name && pkg.Language == consumer.language {
				found = true
				break
			}
		}
		if !found {
			return nil, fmt.Errorf("repository input consumer %q (%s) is missing from discovered packages", consumer.name, consumer.inputs)
		}
		selected[consumer.name] = true
	}
	return selected, nil
}

// withRepositoryInputConsumers adds selected consumers — and their
// prerequisites, but not their dependents — to an affected set. A nil
// affected set means "everything" (force or hash fallback) and is returned
// unchanged; so is any set when nothing was selected.
func withRepositoryInputConsumers(
	graph *directedgraph.Graph,
	affected map[string]bool,
	consumers map[string]bool,
) map[string]bool {
	if affected == nil || len(consumers) == 0 {
		return affected
	}
	union := make(map[string]bool, len(affected)+len(consumers))
	for name := range affected {
		union[name] = true
	}
	for name := range consumers {
		union[name] = true
	}
	return expandAffectedSetWithPrereqs(graph, union)
}

// sortedConsumerNames is for the one-line progress message.
func sortedConsumerNames(consumers map[string]bool) []string {
	names := make([]string, 0, len(consumers))
	for name := range consumers {
		names = append(names, name)
	}
	sort.Strings(names)
	return names
}
