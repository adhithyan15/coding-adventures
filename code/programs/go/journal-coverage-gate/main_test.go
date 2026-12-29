//go:build linux

package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"go/types"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"sort"
	"strconv"
	"strings"
	"testing"
	"time"
)

func TestFixtureOverlayRunsOnlyPinnedScratchFixture(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", "basic"))
	if err != nil {
		t.Fatal(err)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	defer rootFS.Close()
	inputs, err := ReadFixtureInputs(rootFS)
	if err != nil {
		t.Fatal(err)
	}
	sourceDigest := DigestFixtureInputs(inputs)
	manifest, err := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/basic", sourceDigest)
	if err != nil {
		t.Fatal(err)
	}
	if !manifest.Complete || manifest.Measured || len(manifest.LineIDs) != 18 || len(manifest.BranchIDs) != 20 {
		t.Fatalf("unexpected fixture manifest: %#v", manifest)
	}
	rewritten := manifest.Overlay[filepath.Join(root, "fixture.go")]
	negatedStart := strings.Index(string(sourceForTest(root, t)), "!a") + 1
	if negatedStart <= 0 {
		t.Fatal("negation fixture source not found")
	}
	trueID, falseID := findBranchEdge(manifest.BranchIDs, negatedStart, "if", "true"), findBranchEdge(manifest.BranchIDs, negatedStart, "if", "false")
	if trueID < 0 || falseID < 0 {
		t.Fatalf("negation branch IDs missing at byte %d: %#v", negatedStart, manifest.BranchIDs)
	}
	wantNegated := "if !covDecision(" + strconv.Itoa(falseID) + "," + strconv.Itoa(trueID) + ",(a))"
	if !strings.Contains(rewritten, wantNegated) {
		t.Fatalf("negation edge labels were not inverted: want %q in\n%s", wantNegated, rewritten)
	}
	if _, err := BuildFixtureOverlay(fixtureDataRootForTest(), "/workspace/coding-adventures/.codex/worktrees/go-run-intent-journal", rootFS, fixtureModulePath+"/basic", sourceDigest); err == nil {
		t.Fatal("fixture overlay accepted a shipping Journal package path")
	}
	if _, err := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/basic", strings.Repeat("0", 64)); err == nil {
		t.Fatal("fixture overlay accepted a stale source digest")
	}
}

type rangeBranchExpectation struct {
	start int
	kind  string
	edge  string
}

type rangeRunCase struct {
	testName string
	lines    []int
	branches []rangeBranchExpectation
}

type rangeFixtureCandidate struct {
	root            string
	work            string
	binary          string
	original        string
	sourceSHA       string
	identity        ExecutableIdentity
	overlay         FixtureOverlay
	parentRoot      ArtifactParentRoot
	originalResult  CommandResult
	recordedSpecs   []CommandSpec
	recordedResults []CommandResult
}

type rangeFixtureArtifact struct {
	RunID      string     `json:"run_id"`
	SourceSHA  string     `json:"source_sha256"`
	TestStatus int        `json:"test_exit_status"`
	LineIDs    []LineID   `json:"line_ids"`
	BranchIDs  []BranchID `json:"branch_ids"`
	Lines      []uint32   `json:"lines"`
	Branches   []uint32   `json:"branches"`
}

func compileRangeFixture(t *testing.T, name string) *rangeFixtureCandidate {
	t.Helper()
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", name))
	if err != nil {
		t.Fatal(err)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	inputs, err := ReadFixtureInputs(rootFS)
	if err != nil {
		_ = rootFS.Close()
		t.Fatal(err)
	}
	sourceSHA := DigestFixtureInputs(inputs)
	if name == "line-values" {
		logFixtureInputHashes(t, name, inputs, sourceSHA)
	}
	work := scratchTempDirWithRetention(t, "range-"+name+"-", name == "package-init-panic")
	goBin := testGoBinary(t)
	childEnv := testChildEnvironment(t, "linux", "amd64", work)
	original := filepath.Join(work, "fixture.original.test")
	var overlay FixtureOverlay
	var runner CommandRunner = NativeCommandRunner{}
	var recordedRunner *fixtureRecordingRunner
	var originalResult CommandResult
	originalFirst := name == "package-init-value" || name == "package-init-panic"
	if originalFirst {
		recordedRunner = &fixtureRecordingRunner{base: NativeCommandRunner{}}
		runner = recordedRunner
		originalCompileSpec := CommandSpec{
			Path: goBin, Args: []string{"test", "-c", "-o", original}, Dir: root,
			Env: childEnv, Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
		}
		originalCompile := runner.Run(context.Background(), originalCompileSpec)
		if !originalCompile.Started || originalCompile.ExitCode != 0 || originalCompile.StartErr != nil || originalCompile.WaitErr != nil || originalCompile.CleanupErr != nil {
			t.Fatalf("compile original package initializer fixture before overlay construction: %#v\n%s", originalCompile, originalCompile.Stderr)
		}
		originalCandidate := &rangeFixtureCandidate{root: root, work: work, original: original}
		if name == "package-init-value" {
			originalResult = runOriginalFixtureTestWithRunner(t, originalCandidate, "TestPackageInitializersCompleteBeforeTests", runner)
		} else {
			originalSpec := CommandSpec{
				Path: original, Args: []string{"-test.v"}, Dir: root,
				Env: childEnv, Timeout: 30 * time.Second, OutputLimit: 4 << 20,
			}
			originalResult = runner.Run(context.Background(), originalSpec)
			if !originalResult.Started || originalResult.ExitCode == 0 || originalResult.StartErr != nil || originalResult.WaitErr != nil || originalResult.CleanupErr != nil || !bytes.Contains(originalResult.Stderr, []byte("package initialization sentinel")) || bytes.Contains(originalResult.Stdout, []byte("--- RUN")) || bytes.Contains(originalResult.Stdout, []byte("--- PASS")) || originalResult.ArtifactStatus != nil {
				t.Fatalf("original package initializer panic did not stop before tests, before overlay construction: %#v\nstdout=%s\nstderr=%s", originalResult, originalResult.Stdout, originalResult.Stderr)
			}
		}
	}
	if name == "package-init-value" {
		config := fixtureImportConfig{
			goBin: goBin, goos: "linux", goarch: "amd64",
			env: childEnv, runner: recordedRunner, exports: NativeExportDataOpener{},
		}
		overlay, err = buildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/"+name, sourceSHA, &config)
	} else {
		overlay, err = BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/"+name, sourceSHA)
	}
	closeErr := rootFS.Close()
	if err != nil {
		t.Fatal(err)
	}
	if closeErr != nil {
		t.Fatal(closeErr)
	}
	if !overlay.Complete || overlay.Measured {
		t.Fatalf("range fixture is not a complete unmeasured fixture: %#v", overlay)
	}
	work = filepath.Clean(work)
	replacements := make(map[string]string, len(overlay.Overlay))
	for target, body := range overlay.Overlay {
		generated := filepath.Join(work, filepath.Base(target)+".generated.go")
		if err := os.WriteFile(generated, []byte(body), 0o600); err != nil {
			t.Fatal(err)
		}
		replacements[target] = generated
	}
	encoded, err := json.Marshal(struct {
		Replace map[string]string `json:"Replace"`
	}{Replace: replacements})
	if err != nil {
		t.Fatal(err)
	}
	overlayPath := filepath.Join(work, "overlay.json")
	if err := os.WriteFile(overlayPath, encoded, 0o600); err != nil {
		t.Fatal(err)
	}
	binary := filepath.Join(work, "fixture.test")
	if !originalFirst {
		originalSpec := CommandSpec{
			Path: goBin, Args: []string{"test", "-c", "-o", original}, Dir: root,
			Env: childEnv, Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
		}
		if name == "line-values" {
			logLineFixtureCommand(t, "compile original", originalSpec)
		}
		originalCompile := runner.Run(context.Background(), originalSpec)
		if !originalCompile.Started || originalCompile.ExitCode != 0 || originalCompile.StartErr != nil || originalCompile.WaitErr != nil || originalCompile.CleanupErr != nil {
			t.Fatalf("compile original fixture %s: %#v\n%s", name, originalCompile, originalCompile.Stderr)
		}
	}
	overlaySpec := CommandSpec{
		Path: goBin, Args: []string{"test", "-c", "-overlay", overlayPath, "-o", binary}, Dir: root,
		Env: childEnv, Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	}
	if name == "line-values" {
		logLineFixtureCommand(t, "compile overlay", overlaySpec)
		t.Logf("overlay fixture.go sha256=%s source_digest=%s overlay_path=%q generated_go=%q", sha256Hex([]byte(overlay.Overlay[filepath.Join(root, "fixture.go")])), sourceSHA, overlayPath, replacements[filepath.Join(root, "fixture.go")])
	}
	compile := runner.Run(context.Background(), overlaySpec)
	if !compile.Started || compile.ExitCode != 0 || compile.StartErr != nil || compile.WaitErr != nil || compile.CleanupErr != nil {
		t.Fatalf("compile range fixture %s: %#v\n%s", name, compile, compile.Stderr)
	}
	if recordedRunner != nil {
		wantCommandCount := 3
		if name == "package-init-value" {
			wantCommandCount = 4
		}
		if len(recordedRunner.specs) != wantCommandCount {
			t.Fatalf("package initializer command count = %d, want %d ordered original/metadata/overlay commands: %#v", len(recordedRunner.specs), wantCommandCount, recordedRunner.specs)
		}
		for index, spec := range recordedRunner.specs {
			if spec.Dir != root || !reflect.DeepEqual(spec.Env, childEnv) {
				t.Fatalf("package initializer command %d did not preserve the same cwd and complete child environment: %#v", index, spec)
			}
		}
		if recordedRunner.specs[0].Path != goBin || !reflect.DeepEqual(recordedRunner.specs[0].Args, []string{"test", "-c", "-o", original}) || recordedRunner.specs[1].Path != original {
			t.Fatalf("package initializer original compile/run command boundary changed: %#v", recordedRunner.specs)
		}
		if name == "package-init-value" {
			if !reflect.DeepEqual(recordedRunner.specs[1].Args, []string{"-test.run=^TestPackageInitializersCompleteBeforeTests$", "-test.v"}) || recordedRunner.specs[2].Path != goBin || len(recordedRunner.specs[2].Args) < 3 || recordedRunner.specs[2].Args[0] != "list" || recordedRunner.specs[2].Args[1] != "-deps" || recordedRunner.specs[2].Args[2] != "-export" || recordedRunner.specs[3].Path != goBin || !reflect.DeepEqual(recordedRunner.specs[3].Args, overlaySpec.Args) {
				t.Fatalf("package initializer commands were not original compile/run, export discovery, then overlay compile: %#v", recordedRunner.specs)
			}
		} else if !reflect.DeepEqual(recordedRunner.specs[1].Args, []string{"-test.v"}) || recordedRunner.specs[2].Path != goBin || !reflect.DeepEqual(recordedRunner.specs[2].Args, overlaySpec.Args) {
			t.Fatalf("package initializer panic commands were not original compile/run before overlay compile: %#v", recordedRunner.specs)
		}
		t.Logf("package initializer command boundary specs: %#v", recordedRunner.specs)
	}
	identity, err := InspectExecutable(binary)
	if err != nil {
		t.Fatal(err)
	}
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(work)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := parentRoot.Close(); err != nil {
			t.Errorf("close range artifact parent: %v", err)
		}
	})
	return &rangeFixtureCandidate{
		root: root, work: work, binary: binary, original: original, sourceSHA: sourceSHA, identity: identity,
		overlay: overlay, parentRoot: parentRoot, originalResult: originalResult,
		recordedSpecs: func() []CommandSpec {
			if recordedRunner == nil {
				return nil
			}
			return append([]CommandSpec(nil), recordedRunner.specs...)
		}(),
		recordedResults: func() []CommandResult {
			if recordedRunner == nil {
				return nil
			}
			return append([]CommandResult(nil), recordedRunner.results...)
		}(),
	}
}

func runOriginalFixtureTest(t *testing.T, candidate *rangeFixtureCandidate, testName string) {
	_ = runOriginalFixtureTestWithRunner(t, candidate, testName, NativeCommandRunner{})
}

func runOriginalFixtureTestWithRunner(t *testing.T, candidate *rangeFixtureCandidate, testName string, runner CommandRunner) CommandResult {
	t.Helper()
	spec := CommandSpec{
		Path: candidate.original, Args: []string{"-test.run=^" + testName + "$", "-test.v"}, Dir: candidate.root,
		Env: testChildEnvironment(t, "linux", "amd64", candidate.work), Timeout: 30 * time.Second, OutputLimit: 4 << 20,
	}
	if filepath.Base(candidate.root) == "line-values" {
		logLineFixtureCommand(t, "run original selected test", spec)
	}
	result := runner.Run(context.Background(), spec)
	if !result.Started || result.ExitCode != 0 || result.StartErr != nil || result.WaitErr != nil || result.CleanupErr != nil {
		t.Fatalf("original fixture test %s failed: %#v\nstdout=%s\nstderr=%s", testName, result, result.Stdout, result.Stderr)
	}
	if !bytes.Contains(result.Stdout, []byte("--- PASS: "+testName)) {
		t.Fatalf("original fixture test %s did not execute: %s", testName, result.Stdout)
	}
	if filepath.Base(candidate.root) == "line-values" {
		t.Logf("original selected test complete: name=%q exit=%d", testName, result.ExitCode)
	}
	return result
}

func runRangeFixtureTest(t *testing.T, candidate *rangeFixtureCandidate, testName string, serial int) rangeFixtureArtifact {
	t.Helper()
	runID := "range-run-" + strconv.Itoa(serial)
	run, err := candidate.parentRoot.CreateRun(runID)
	if err != nil {
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, runID, candidate.sourceSHA, "linux/amd64", "go1.26.1", candidate.identity)
	if err != nil {
		_ = run.Close()
		t.Fatal(err)
	}
	spec := CommandSpec{
		Path: candidate.binary, Args: []string{"-test.run=^" + testName + "$", "-test.v"}, Dir: candidate.root,
		Env: testChildEnvironment(t, "linux", "amd64", candidate.work), Timeout: 30 * time.Second,
		OutputLimit: 4 << 20, Artifact: binding,
	}
	if filepath.Base(candidate.root) == "line-values" {
		logLineFixtureCommand(t, "run overlay selected test", spec)
		t.Logf("overlay artifact binding: run_id=%q source_sha=%s build_context=%s toolchain=%s binary_sha=%s binary_size=%d run_dir=%q", runID, candidate.sourceSHA, binding.buildCtx, binding.toolchain, binding.binarySHA, binding.binarySize, run.(*nativeArtifactRun).root)
	}
	result := (NativeCommandRunner{}).Run(context.Background(), spec)
	status, validationErr := ValidateChildArtifactStatus(result, binding)
	if validationErr != nil {
		_ = run.Close()
		t.Fatalf("range child %s: status=%#v validation=%v result=%#v\nstdout=%s\nstderr=%s", testName, status, validationErr, result, result.Stdout, result.Stderr)
	}
	if !bytes.Contains(result.Stdout, []byte("--- PASS: "+testName)) {
		_ = run.Close()
		t.Fatalf("selected range test %s did not execute: %s", testName, result.Stdout)
	}
	read := ReadSnapshot(run.Reader(), "snapshot.json", 1<<20)
	closeErr := run.Close()
	if read.Err != nil || closeErr != nil {
		t.Fatalf("read/close range snapshot: read=%v close=%v", read.Err, closeErr)
	}
	var artifact rangeFixtureArtifact
	if err := json.Unmarshal(read.Bytes, &artifact); err != nil {
		t.Fatal(err)
	}
	if artifact.RunID != runID || artifact.SourceSHA != candidate.sourceSHA || artifact.TestStatus != 0 {
		t.Fatalf("range snapshot provenance/status mismatch: %#v", artifact)
	}
	if filepath.Base(candidate.root) == "line-values" {
		t.Logf("overlay selected test complete: name=%q exit=%d status=%d hit_lines=%v", testName, result.ExitCode, artifact.TestStatus, hitLineNumbers(artifact, candidate.overlay))
	}
	return artifact
}

func packageInitializerExpectedIDs() []LineID {
	return []LineID{
		{File: "fixture.go", Line: 7, Role: "var-decl"},
		{File: "fixture.go", Line: 8, Role: "call-or-conversion-provisional+package-var-init+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 9, Role: "call-or-conversion-provisional+package-var-init+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 10, Role: "typed-ident-runtime-use"},
		{File: "fixture.go", Line: 15, Role: "literal+return"},
		{File: "fixture.go", Line: 19, Role: "incdec"},
		{File: "fixture.go", Line: 20, Role: "call-or-conversion-provisional+package-selector-use+return+typed-ident-runtime-use"},
	}
}

func assertPackageInitializerHits(artifact rangeFixtureArtifact, overlay FixtureOverlay, want []int) error {
	if !reflect.DeepEqual(artifact.LineIDs, overlay.LineIDs) {
		return fmt.Errorf("package initializer snapshot line IDs differ from the checked inventory")
	}
	if len(overlay.BranchIDs) != 0 || len(artifact.BranchIDs) != 0 || len(artifact.Branches) != 0 {
		return fmt.Errorf("package initializer fixture must have an empty branch inventory and hit vector")
	}
	if len(artifact.Lines) != len(overlay.LineIDs) {
		return fmt.Errorf("package initializer line hit vector length = %d, want %d", len(artifact.Lines), len(overlay.LineIDs))
	}
	got := hitLineNumbers(artifact, overlay)
	if !equalLineNumbers(got, want) {
		return fmt.Errorf("package initializer exact-hit assertion: got %v, want %v", got, want)
	}
	return nil
}

func TestPackageInitializerFixtures(t *testing.T) {
	value := compileRangeFixture(t, "package-init-value")
	if !reflect.DeepEqual(value.overlay.LineIDs, packageInitializerExpectedIDs()) {
		t.Fatalf("package initializer raw IDs = %#v, want %#v", value.overlay.LineIDs, packageInitializerExpectedIDs())
	}
	if len(value.overlay.BranchIDs) != 0 {
		t.Fatalf("package initializer branch inventory is not empty: %#v", value.overlay.BranchIDs)
	}
	runtimeSource := value.overlay.Overlay[filepath.Join(value.root, "coverage_hook.go")]
	for _, declaration := range []string{"var fixtureLineBits [7]atomic.Uint32\n", "var fixtureBranchBits [0]atomic.Uint32\n"} {
		if !strings.Contains(runtimeSource, declaration) {
			t.Fatalf("generated counter storage is not package-level zero-initialized storage: missing %q", declaration)
		}
	}
	if !value.originalResult.Started || value.originalResult.ExitCode != 0 || !bytes.Contains(value.originalResult.Stdout, []byte("--- PASS: TestPackageInitializersCompleteBeforeTests")) {
		t.Fatalf("original package initializer fixture was not run successfully before overlay construction: %#v", value.originalResult)
	}
	artifact := runRangeFixtureTest(t, value, "TestPackageInitializersCompleteBeforeTests", 980)
	if err := assertPackageInitializerHits(artifact, value.overlay, []int{7, 8, 9, 10, 15, 19, 20}); err != nil {
		t.Fatal(err)
	}

	var retainedWork, retainedRun, retainedDiagnostic string
	t.Run("initializer-panic-retention-boundary", func(t *testing.T) {
		panicCandidate := compileRangeFixture(t, "package-init-panic")
		wantPanicIDs := []LineID{
			{File: "fixture.go", Line: 3, Role: "var-decl"},
			{File: "fixture.go", Line: 4, Role: "call-or-conversion-provisional+package-var-init+typed-ident-runtime-use"},
			{File: "fixture.go", Line: 8, Role: "call-or-conversion-provisional+expr-stmt+literal+typed-ident-runtime-use"},
		}
		if !reflect.DeepEqual(panicCandidate.overlay.LineIDs, wantPanicIDs) || len(panicCandidate.overlay.BranchIDs) != 0 {
			t.Fatalf("package initializer panic IDs = %#v branches=%#v, want %#v and no branches", panicCandidate.overlay.LineIDs, panicCandidate.overlay.BranchIDs, wantPanicIDs)
		}

		originalResult := panicCandidate.originalResult
		if !originalResult.Started || originalResult.ExitCode == 0 || originalResult.StartErr != nil || originalResult.WaitErr != nil || originalResult.CleanupErr != nil || !bytes.Contains(originalResult.Stderr, []byte("package initialization sentinel")) || bytes.Contains(originalResult.Stdout, []byte("--- PASS: TestPackageInitializerDoesNotReachTests")) {
			t.Fatalf("original package initializer panic did not stop before tests: %#v\nstdout=%s\nstderr=%s", originalResult, originalResult.Stdout, originalResult.Stderr)
		}

		runID := "package-init-panic-run-981"
		run, err := panicCandidate.parentRoot.CreateRun(runID)
		if err != nil {
			t.Fatal(err)
		}
		binding, err := NewRunArtifactBinding(run, runID, panicCandidate.sourceSHA, "linux/amd64", "go1.26.1", panicCandidate.identity)
		if err != nil {
			_ = run.Close()
			t.Fatal(err)
		}
		panicSpec := CommandSpec{
			Path: panicCandidate.binary, Args: []string{"-test.run=^TestPackageInitializerDoesNotReachTests$", "-test.v"},
			Dir: panicCandidate.root, Env: testChildEnvironment(t, "linux", "amd64", panicCandidate.work),
			Timeout: 30 * time.Second, OutputLimit: 4 << 20, Artifact: binding,
		}
		panicResult := (NativeCommandRunner{}).Run(context.Background(), panicSpec)
		if !panicResult.Started || panicResult.ExitCode == 0 || panicResult.StartErr != nil || panicResult.WaitErr != nil || panicResult.CleanupErr != nil || !bytes.Contains(panicResult.Stderr, []byte("package initialization sentinel")) {
			_ = run.Close()
			t.Fatalf("overlay package initializer panic did not fail during init: %#v\nstdout=%s\nstderr=%s", panicResult, panicResult.Stdout, panicResult.Stderr)
		}
		_, statusErr := ValidateChildArtifactStatus(panicResult, binding)
		if statusErr == nil {
			_ = run.Close()
			t.Fatal("pre-TestMain package initialization panic returned a valid child status")
		}
		read := ReadSnapshot(run.Reader(), "snapshot.json", 1<<20)
		closeErr := run.Close()
		if read.Err == nil || closeErr != nil {
			t.Fatalf("pre-TestMain panic snapshot state: read=%v close=%v", read.Err, closeErr)
		}

		commands := append([]CommandSpec(nil), panicCandidate.recordedSpecs...)
		results := append([]CommandResult(nil), panicCandidate.recordedResults...)
		commands = append(commands, panicSpec)
		results = append(results, panicResult)
		retainedWork = panicCandidate.work
		retainedRun = filepath.Join(retainedWork, runID)
		retainedDiagnostic = filepath.Join(retainedWork, "initializer-failure-diagnostics.json")
		if err := writePackageInitializerFailureDiagnostics(retainedDiagnostic, retainedWork, panicCandidate, commands, results, statusErr, read.Err, closeErr); err != nil {
			t.Fatalf("persist package initializer failure diagnostics: %v", err)
		}
	})
	if t.Failed() {
		return
	}
	for _, path := range []string{retainedWork, retainedRun, retainedDiagnostic} {
		info, err := os.Lstat(path)
		if err != nil || path != retainedDiagnostic && !info.IsDir() || path == retainedDiagnostic && !info.Mode().IsRegular() {
			t.Fatalf("retained initializer failure path missing after inner cleanup boundary: path=%q info=%v err=%v", path, info, err)
		}
	}
	if _, err := os.Lstat(filepath.Join(retainedRun, "snapshot.json")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("pre-TestMain failure unexpectedly retained a valid snapshot path: %v", err)
	}
	diagnosticBytes, err := os.ReadFile(retainedDiagnostic)
	if err != nil {
		t.Fatal(err)
	}
	var retained packageInitializerFailureDiagnostics
	if err := json.Unmarshal(diagnosticBytes, &retained); err != nil {
		t.Fatalf("decode retained initializer failure diagnostics: %v", err)
	}
	if retained.WorkRoot != retainedWork || retained.FailedRunRoot != retainedRun || retained.SnapshotPathExpectedAbsent != filepath.Join(retainedRun, "snapshot.json") || len(retained.Commands) != 4 || retained.StatusValidationError == "" || retained.SnapshotReadError == "" {
		t.Fatalf("retained initializer failure provenance is incomplete: %#v", retained)
	}
	if !retained.Commands[0].Started || retained.Commands[0].ExitCode != 0 || !retained.Commands[1].Started || retained.Commands[1].ExitCode == 0 || !retained.Commands[2].Started || retained.Commands[2].ExitCode != 0 || !retained.Commands[3].Started || retained.Commands[3].ExitCode == 0 || retained.Commands[3].ArtifactStatusPresent {
		t.Fatalf("retained initializer command results do not describe original compile/panic then overlay compile/panic: %#v", retained.Commands)
	}
	for _, command := range retained.Commands {
		for _, captured := range []struct {
			name string
			size int
			sum  string
		}{{command.StdoutPath, command.StdoutSize, command.StdoutSHA256}, {command.StderrPath, command.StderrSize, command.StderrSHA256}} {
			if filepath.Base(captured.name) != captured.name {
				t.Fatalf("retained diagnostic output path escaped work root: %q", captured.name)
			}
			path := filepath.Join(retainedWork, captured.name)
			size, sum, err := fileSizeAndSHA256(path)
			if err != nil || size != int64(captured.size) || sum != captured.sum {
				t.Fatalf("retained diagnostic output readback mismatch: path=%q size=%d/%d sha=%s/%s err=%v", path, size, captured.size, sum, captured.sum, err)
			}
		}
	}
	for _, binary := range []struct {
		path string
		size int64
		sum  string
	}{{retained.OriginalBinaryPath, retained.OriginalBinarySize, retained.OriginalBinarySHA256}, {retained.OverlayBinaryPath, retained.OverlayBinarySize, retained.OverlayBinarySHA256}} {
		size, sum, err := fileSizeAndSHA256(binary.path)
		if err != nil || size != binary.size || sum != binary.sum {
			t.Fatalf("retained initializer test binary readback mismatch: path=%q size=%d/%d sha=%s/%s err=%v", binary.path, size, binary.size, sum, binary.sum, err)
		}
	}
	diagnosticHash := sha256.Sum256(diagnosticBytes)
	t.Logf("retained package-init-panic failure evidence after cleanup boundary: work=%q run=%q diagnostics=%q diagnostics_size=%d diagnostics_sha256=%x", retainedWork, retainedRun, retainedDiagnostic, len(diagnosticBytes), diagnosticHash)
}

func TestPackageInitializerCompiledMutantsFailHandwrittenOracles(t *testing.T) {
	candidate := compileRangeFixture(t, "package-init-value")
	lineIndex := func(line int) int {
		for index, id := range candidate.overlay.LineIDs {
			if id.File == "fixture.go" && id.Line == line {
				return index
			}
		}
		t.Fatalf("package initializer line ID %d is missing", line)
		return -1
	}
	originalSource := candidate.overlay.Overlay[filepath.Join(candidate.root, "fixture.go")]
	line9Needle := "covLine(" + strconv.Itoa(lineIndex(9)) + ");"
	if strings.Count(originalSource, line9Needle) != 1 {
		t.Fatalf("line-9 package initializer probe is not unique: %q", line9Needle)
	}
	droppedLine9 := strings.Replace(originalSource, line9Needle, "", 1)

	callStart := strings.Index(originalSource, "makeInitializationError(")
	if callStart < 0 {
		t.Fatal("rendered package initializer call is missing")
	}
	open := strings.Index(originalSource[callStart:], "(") + callStart
	depth, callEnd := 0, -1
	for i := open; i < len(originalSource); i++ {
		switch originalSource[i] {
		case '(':
			depth++
		case ')':
			depth--
			if depth == 0 {
				callEnd = i + 1
				i = len(originalSource)
			}
		}
	}
	if callEnd < 0 {
		t.Fatal("rendered package initializer call parentheses are unbalanced")
	}
	callText := originalSource[callStart:callEnd]
	returnCall := "return (" + callText + ")"
	if strings.Count(originalSource, returnCall) != 1 {
		t.Fatalf("rendered initializer return is not unique: %q", returnCall)
	}
	duplicateInitializer := strings.Replace(originalSource, returnCall, "first := "+callText+"; _ = "+callText+"; return first", 1)

	mutants := []struct {
		name   string
		source string
	}{
		{name: "drop-package-init-line-9-probe", source: droppedLine9},
		{name: "duplicate-package-init-callback", source: duplicateInitializer},
	}
	for index, mutant := range mutants {
		t.Run(mutant.name, func(t *testing.T) {
			binary, work := compileLineOverlayMutation(t, candidate, mutant.name, mutant.source)
			artifact, output := runLineOverlayMutation(t, candidate, binary, work, "TestPackageInitializersCompleteBeforeTests", 982+index)
			if mutant.name == "drop-package-init-line-9-probe" {
				if artifact.TestStatus != 0 {
					t.Fatalf("line-9 mutant did not reach a passing child test: status=%d output=%s", artifact.TestStatus, output)
				}
				err := assertPackageInitializerHits(artifact, candidate.overlay, []int{7, 8, 9, 10, 15, 19, 20})
				if err == nil || !strings.Contains(err.Error(), "package initializer exact-hit assertion: got [7 8 10 15 19 20], want [7 8 9 10 15 19 20]") {
					t.Fatalf("compiled line-9 mutant did not fail the named exact-hit oracle: %v", err)
				}
				return
			}
			if artifact.TestStatus != 1 || !strings.Contains(output, "initializer calls = 2, want 1") {
				t.Fatalf("compiled duplicate-initializer mutant did not fail the callback-count assertion: status=%d output=%s", artifact.TestStatus, output)
			}
		})
	}
}

func TestPackageInitializerAdmissionGuards(t *testing.T) {
	cases := []struct {
		name, source, want string
	}{
		{
			name:   "name-and-initializer-must-start-on-one-line",
			source: "package fixture\nvar initialized =\n    initialValue()\nfunc initialValue() int { return 1 }\n",
			want:   "package-scope variable name and initializer must start on the same physical line",
		},
		{
			name:   "zero-initialized-package-var-remains-refused",
			source: "package fixture\nvar initialized int\n",
			want:   "package-scope zero-initialized vars are not supported",
		},
	}
	for _, item := range cases {
		t.Run(item.name, func(t *testing.T) {
			fset := token.NewFileSet()
			file, err := parser.ParseFile(fset, "fixture.go", item.source, parser.AllErrors)
			if err != nil {
				t.Fatalf("witness source did not parse: %v", err)
			}
			info := &types.Info{Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object), Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object), Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance)}
			config := types.Config{}
			if _, err := config.Check(fixtureModulePath+"/package-init-refusal-"+item.name, fset, []*ast.File{file}, info); err != nil {
				t.Fatalf("valid-Go witness did not type-check: %v", err)
			}
			inventory := AnalyzeParsedSource("fixture.go", []byte(item.source), fset, file, info)
			err = rejectUnsupportedFixture(file, fset, inventory.Branches, info)
			if err == nil || !strings.Contains(err.Error(), item.want) {
				t.Fatalf("package initializer guard = %v, want %q", err, item.want)
			}
		})
	}
}

func assertRangeInventory(t *testing.T, candidate *rangeFixtureCandidate, wantLines []int, wantBranches []rangeBranchExpectation) {
	t.Helper()
	gotLines := make(map[int]bool, len(candidate.overlay.LineIDs))
	for _, id := range candidate.overlay.LineIDs {
		if id.File != "fixture.go" {
			t.Fatalf("fixture line ID has unexpected physical source name: %#v", id)
		}
		gotLines[id.Line] = true
	}
	wantLineSet := make(map[int]bool, len(wantLines))
	for _, line := range wantLines {
		wantLineSet[line] = true
	}
	if len(gotLines) != len(wantLineSet) {
		t.Fatalf("range line inventory got %#v, want %#v", gotLines, wantLineSet)
	}
	for line := range wantLineSet {
		if !gotLines[line] {
			t.Fatalf("range line %d missing from inventory %#v", line, gotLines)
		}
	}
	gotBranches := make(map[string]bool, len(candidate.overlay.BranchIDs))
	for _, id := range candidate.overlay.BranchIDs {
		if id.File != "fixture.go" {
			t.Fatalf("fixture branch ID has unexpected physical source name: %#v", id)
		}
		key := branchKey(id.Start, id.Kind) + ":" + id.Edge
		if gotBranches[key] {
			t.Fatalf("duplicate raw range branch ID %s", key)
		}
		gotBranches[key] = true
	}
	wantBranchSet := make(map[string]bool, len(wantBranches))
	for _, branch := range wantBranches {
		wantBranchSet[branchKey(branch.start, branch.kind)+":"+branch.edge] = true
	}
	if len(gotBranches) != len(wantBranchSet) {
		t.Fatalf("range branch inventory got %#v, want %#v", gotBranches, wantBranchSet)
	}
	for branch := range wantBranchSet {
		if !gotBranches[branch] {
			t.Fatalf("range branch %s missing from inventory %#v", branch, gotBranches)
		}
	}
}

func assertRangeHits(t *testing.T, artifact rangeFixtureArtifact, overlay FixtureOverlay, wantLines []int, wantBranches []rangeBranchExpectation) {
	t.Helper()
	if len(artifact.Lines) != len(overlay.LineIDs) || len(artifact.Branches) != len(overlay.BranchIDs) {
		t.Fatalf("snapshot ID/hit vector lengths differ: lines %d/%d branches %d/%d", len(artifact.Lines), len(overlay.LineIDs), len(artifact.Branches), len(overlay.BranchIDs))
	}
	lineHits := map[int]bool{}
	for i, hit := range artifact.Lines {
		if hit > 1 {
			t.Fatalf("line hit bit %d is not boolean: %d", i, hit)
		}
		if hit == 1 {
			lineHits[overlay.LineIDs[i].Line] = true
		}
	}
	wantLineSet := map[int]bool{}
	for _, line := range wantLines {
		wantLineSet[line] = true
	}
	if len(lineHits) != len(wantLineSet) {
		t.Fatalf("line hits got %#v, want %#v", lineHits, wantLineSet)
	}
	for line := range wantLineSet {
		if !lineHits[line] {
			t.Fatalf("line %d not hit: got %#v want %#v", line, lineHits, wantLineSet)
		}
	}
	branchHits := map[string]bool{}
	for i, hit := range artifact.Branches {
		if hit > 1 {
			t.Fatalf("branch hit bit %d is not boolean: %d", i, hit)
		}
		if hit == 1 {
			id := overlay.BranchIDs[i]
			branchHits[branchKey(id.Start, id.Kind)+":"+id.Edge] = true
		}
	}
	wantBranchSet := map[string]bool{}
	for _, branch := range wantBranches {
		wantBranchSet[branchKey(branch.start, branch.kind)+":"+branch.edge] = true
	}
	if len(branchHits) != len(wantBranchSet) {
		t.Fatalf("branch hits got %#v, want %#v", branchHits, wantBranchSet)
	}
	for branch := range wantBranchSet {
		if !branchHits[branch] {
			t.Fatalf("branch %s not hit: got %#v want %#v", branch, branchHits, wantBranchSet)
		}
	}
}

func TestRangeFixtureInventoryAndRuntimeHits(t *testing.T) {
	rangeBranch := func(start int, edge string) rangeBranchExpectation {
		return rangeBranchExpectation{start: start, kind: "range-guard", edge: edge}
	}
	ifBranch := func(start int, edge string) rangeBranchExpectation {
		return rangeBranchExpectation{start: start, kind: "if", edge: edge}
	}
	rangeEdges := func(start int) []rangeBranchExpectation {
		return []rangeBranchExpectation{rangeBranch(start, "false-exhausted"), rangeBranch(start, "true-body")}
	}
	fixtures := []struct {
		name     string
		lines    []int
		branches []rangeBranchExpectation
		cases    []rangeRunCase
	}{
		{
			name: "range-byte", lines: []int{4, 5, 6, 7, 8, 11},
			branches: append(rangeEdges(76), ifBranch(146, "false"), ifBranch(146, "true")),
			cases: []rangeRunCase{
				{testName: "TestEmpty", lines: []int{4, 5, 11}, branches: []rangeBranchExpectation{rangeBranch(76, "false-exhausted")}},
				{testName: "TestOneTrue", lines: []int{4, 5, 6, 7, 8, 11}, branches: []rangeBranchExpectation{rangeBranch(76, "true-body"), rangeBranch(76, "false-exhausted"), ifBranch(146, "true")}},
				{testName: "TestOneFalse", lines: []int{4, 5, 6, 7, 11}, branches: []rangeBranchExpectation{rangeBranch(76, "true-body"), rangeBranch(76, "false-exhausted"), ifBranch(146, "false")}},
			},
		},
		{
			name: "range-event", lines: []int{5, 6, 7, 8, 9, 12},
			branches: append(rangeEdges(116), ifBranch(188, "false"), ifBranch(188, "true")),
			cases: []rangeRunCase{
				{testName: "TestEmpty", lines: []int{5, 6, 12}, branches: []rangeBranchExpectation{rangeBranch(116, "false-exhausted")}},
				{testName: "TestOneTrue", lines: []int{5, 6, 7, 8, 9, 12}, branches: []rangeBranchExpectation{rangeBranch(116, "true-body"), rangeBranch(116, "false-exhausted"), ifBranch(188, "true")}},
				{testName: "TestOneFalse", lines: []int{5, 6, 7, 8, 12}, branches: []rangeBranchExpectation{rangeBranch(116, "true-body"), rangeBranch(116, "false-exhausted"), ifBranch(188, "false")}},
			},
		},
		{
			name: "range-shadow", lines: []int{6, 7, 8, 9, 10, 13}, branches: rangeEdges(177),
			cases: []rangeRunCase{
				{testName: "TestEmpty", lines: []int{6, 7, 13}, branches: []rangeBranchExpectation{rangeBranch(177, "false-exhausted")}},
				{testName: "TestCaptureOnly", lines: []int{6, 7, 8, 9, 13}, branches: []rangeBranchExpectation{rangeBranch(177, "true-body"), rangeBranch(177, "false-exhausted")}},
				{testName: "TestCaptureThenRead", lines: []int{6, 7, 8, 9, 10, 13}, branches: []rangeBranchExpectation{rangeBranch(177, "true-body"), rangeBranch(177, "false-exhausted")}},
			},
		},
		{
			name: "range-return", lines: []int{4, 5, 7}, branches: rangeEdges(53),
			cases: []rangeRunCase{
				{testName: "TestEmpty", lines: []int{4, 7}, branches: []rangeBranchExpectation{rangeBranch(53, "false-exhausted")}},
				{testName: "TestEarlyReturn", lines: []int{4, 5}, branches: []rangeBranchExpectation{rangeBranch(53, "true-body")}},
			},
		},
		{
			name: "range-expression-panic", lines: []int{4, 7, 8}, branches: rangeEdges(88),
			cases: []rangeRunCase{{testName: "TestRangeExpressionPanic", lines: []int{4, 7}}},
		},
		{
			name: "range-counted", lines: []int{4, 5, 8, 9, 10, 12}, branches: rangeEdges(183),
			cases: []rangeRunCase{
				{testName: "TestEmpty", lines: []int{4, 5, 8, 9, 12}, branches: []rangeBranchExpectation{rangeBranch(183, "false-exhausted")}},
				{testName: "TestTwoValues", lines: []int{4, 5, 8, 9, 10, 12}, branches: []rangeBranchExpectation{rangeBranch(183, "true-body"), rangeBranch(183, "false-exhausted")}},
			},
		},
		{
			name: "range-body-panic", lines: []int{4, 7, 8}, branches: rangeEdges(102),
			cases: []rangeRunCase{{testName: "TestBodyPanic", lines: []int{4, 7, 8}, branches: []rangeBranchExpectation{rangeBranch(102, "true-body")}}},
		},
		{
			name: "range-fresh", lines: []int{6, 7, 8, 9, 12}, branches: rangeEdges(182),
			cases: []rangeRunCase{
				{testName: "TestEmpty", lines: []int{6, 7, 12}, branches: []rangeBranchExpectation{rangeBranch(182, "false-exhausted")}},
				{testName: "TestFreshThenRead", lines: []int{6, 7, 8, 9, 12}, branches: []rangeBranchExpectation{rangeBranch(182, "true-body"), rangeBranch(182, "false-exhausted")}},
			},
		},
	}
	serial := 0
	for _, fixture := range fixtures {
		t.Run(fixture.name, func(t *testing.T) {
			candidate := compileRangeFixture(t, fixture.name)
			assertRangeInventory(t, candidate, fixture.lines, fixture.branches)
			for _, runCase := range fixture.cases {
				serial++
				runOriginalFixtureTest(t, candidate, runCase.testName)
				artifact := runRangeFixtureTest(t, candidate, runCase.testName, serial)
				assertRangeHits(t, artifact, candidate.overlay, runCase.lines, runCase.branches)
			}
		})
	}
}

func TestRangeUnsupportedFixturesCompileThenFailClosed(t *testing.T) {
	fixtures := []struct {
		name    string
		message string
	}{
		{name: "reject-break", message: "range-targeted-break"},
		{name: "reject-continue", message: "range-targeted-continue"},
		{name: "reject-label", message: "unsupported/label"},
		{name: "reject-goto", message: "unsupported/goto"},
		{name: "reject-assign", message: ":= slice bindings"},
		{name: "reject-map", message: "[]byte or []Event"},
		{name: "reject-named-byte", message: "[]byte or []Event"},
		{name: "reject-named-slice", message: "[]byte or []Event"},
	}
	for _, fixture := range fixtures {
		t.Run(fixture.name, func(t *testing.T) {
			root, err := filepath.Abs(filepath.Join("testdata", "fixtures", fixture.name))
			if err != nil {
				t.Fatal(err)
			}
			work := scratchTempDir(t, "range-negative-"+fixture.name+"-")
			goBin := testGoBinary(t)
			binary := filepath.Join(work, "fixture.test")
			compile := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
				Path: goBin, Args: []string{"test", "-c", "-o", binary}, Dir: root,
				Env: testChildEnvironment(t, "linux", "amd64", work), Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
			})
			if !compile.Started || compile.ExitCode != 0 || compile.StartErr != nil || compile.WaitErr != nil || compile.CleanupErr != nil {
				t.Fatalf("negative fixture %s is not valid Go: %#v\n%s", fixture.name, compile, compile.Stderr)
			}
			rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
			if err != nil {
				t.Fatal(err)
			}
			inputs, err := ReadFixtureInputs(rootFS)
			if err != nil {
				_ = rootFS.Close()
				t.Fatal(err)
			}
			_, overlayErr := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/"+fixture.name, DigestFixtureInputs(inputs))
			closeErr := rootFS.Close()
			if overlayErr == nil || !strings.Contains(overlayErr.Error(), fixture.message) {
				t.Fatalf("negative fixture was not rejected for %q: %v", fixture.message, overlayErr)
			}
			if closeErr != nil {
				t.Fatal(closeErr)
			}
		})
	}
}

func TestSwitchFixturesInventoryAndRuntimeHits(t *testing.T) {
	switchBranch := func(start int, edge string) rangeBranchExpectation {
		return rangeBranchExpectation{start: start, kind: "switch-equality", edge: edge}
	}
	ifBranch := func(start int, edge string) rangeBranchExpectation {
		return rangeBranchExpectation{start: start, kind: "if", edge: edge}
	}
	falseAt := func(start int) rangeBranchExpectation {
		return switchBranch(start, "false-next-comparison-or-no-match")
	}
	trueAt := func(start int) rangeBranchExpectation { return switchBranch(start, "true-dispatch") }
	fixtures := []struct {
		name     string
		lines    []int
		branches []rangeBranchExpectation
		cases    []rangeRunCase
	}{
		{
			name:     "switch-s",
			lines:    []int{7, 8, 9, 10, 11, 12, 14, 15, 16, 17, 19, 21},
			branches: []rangeBranchExpectation{falseAt(205), trueAt(205), falseAt(214), trueAt(214), falseAt(329), trueAt(329), ifBranch(262, "false"), ifBranch(262, "true")},
			cases: []rangeRunCase{
				{testName: "TestFirstMatchNoBreak", lines: []int{7, 8, 9, 10, 11, 14, 21}, branches: []rangeBranchExpectation{trueAt(205), ifBranch(262, "false")}},
				{testName: "TestFirstMatchBreak", lines: []int{7, 8, 9, 10, 11, 12, 21}, branches: []rangeBranchExpectation{trueAt(205), ifBranch(262, "true")}},
				{testName: "TestSecondMatch", lines: []int{7, 8, 9, 10, 11, 14, 21}, branches: []rangeBranchExpectation{falseAt(205), trueAt(214), ifBranch(262, "false")}},
				{testName: "TestThirdMatch", lines: []int{7, 8, 9, 15, 16, 17, 21}, branches: []rangeBranchExpectation{falseAt(205), falseAt(214), trueAt(329)}},
				{testName: "TestDefault", lines: []int{7, 8, 9, 15, 19, 21}, branches: []rangeBranchExpectation{falseAt(205), falseAt(214), falseAt(329)}},
				{testName: "TestFirstPanic", lines: []int{7, 8, 9}},
				{testName: "TestSecondPanic", lines: []int{7, 8, 9}, branches: []rangeBranchExpectation{falseAt(205)}},
				{testName: "TestThirdPanic", lines: []int{7, 8, 9, 15}, branches: []rangeBranchExpectation{falseAt(205), falseAt(214)}},
			},
		},
		{
			name: "switch-m", lines: []int{14, 16, 17, 18, 20},
			branches: []rangeBranchExpectation{falseAt(358), trueAt(358), falseAt(368), trueAt(368), falseAt(378), trueAt(378), falseAt(393), trueAt(393), falseAt(402), trueAt(402), falseAt(415), trueAt(415), falseAt(426), trueAt(426)},
			cases: []rangeRunCase{
				{testName: "TestFirstCase", lines: []int{14, 16, 17, 18}, branches: []rangeBranchExpectation{trueAt(358)}},
				{testName: "TestMiddleCase", lines: []int{14, 16, 17, 18}, branches: []rangeBranchExpectation{falseAt(358), falseAt(368), falseAt(378), trueAt(393)}},
				{testName: "TestNoMatch", lines: []int{14, 16, 17, 20}, branches: []rangeBranchExpectation{falseAt(358), falseAt(368), falseAt(378), falseAt(393), falseAt(402), falseAt(415), falseAt(426)}},
			},
		},
		{
			name: "switch-n", lines: []int{5, 6, 7, 9},
			branches: []rangeBranchExpectation{falseAt(114), trueAt(114)},
			cases: []rangeRunCase{
				{testName: "TestMatch", lines: []int{5, 6, 7}, branches: []rangeBranchExpectation{trueAt(114)}},
				{testName: "TestNoMatch", lines: []int{5, 6, 9}, branches: []rangeBranchExpectation{falseAt(114)}},
			},
		},
		{
			name: "switch-t", lines: []int{5, 6, 7, 9},
			branches: []rangeBranchExpectation{falseAt(123), trueAt(123)},
			cases:    []rangeRunCase{{testName: "TestTagPanic", lines: []int{5}}},
		},
		{
			name: "switch-c", lines: []int{5, 6, 7, 9},
			branches: []rangeBranchExpectation{falseAt(90), trueAt(90), falseAt(93), trueAt(93)},
			cases: []rangeRunCase{
				{testName: "TestSeven", lines: []int{5, 6, 7}, branches: []rangeBranchExpectation{trueAt(90)}},
				{testName: "TestNine", lines: []int{5, 6, 7}, branches: []rangeBranchExpectation{falseAt(90), trueAt(93)}},
				{testName: "TestEleven", lines: []int{5, 6, 9}, branches: []rangeBranchExpectation{falseAt(90), falseAt(93)}},
			},
		},
		{
			name: "switch-hygiene", lines: []int{5, 6, 7, 9},
			branches: []rangeBranchExpectation{falseAt(108), trueAt(108)},
			cases: []rangeRunCase{
				{testName: "TestHygieneMatch", lines: []int{5, 6, 7}, branches: []rangeBranchExpectation{trueAt(108)}},
				{testName: "TestHygieneMiss", lines: []int{5, 6, 9}, branches: []rangeBranchExpectation{falseAt(108)}},
			},
		},
	}
	serial := 100
	for _, fixture := range fixtures {
		t.Run(fixture.name, func(t *testing.T) {
			candidate := compileRangeFixture(t, fixture.name)
			assertRangeInventory(t, candidate, fixture.lines, fixture.branches)
			for _, runCase := range fixture.cases {
				serial++
				runOriginalFixtureTest(t, candidate, runCase.testName)
				artifact := runRangeFixtureTest(t, candidate, runCase.testName, serial)
				assertRangeHits(t, artifact, candidate.overlay, runCase.lines, runCase.branches)
			}
		})
	}
}

func TestLineValueFixtureInventoryAndRuntimeHits(t *testing.T) {
	candidate := compileRangeFixture(t, "line-values")
	wantLines := []int{10, 14, 16, 17, 18, 21, 22, 23, 26}
	assertRangeInventory(t, candidate, wantLines, nil)
	if len(candidate.overlay.BranchIDs) != 0 {
		t.Fatalf("line-value fixture unexpectedly has C1 branches: %#v", candidate.overlay.BranchIDs)
	}
	wantRoles := []string{
		"binary-expr+return+typed-ident-runtime-use",
		"assign+composite-literal+unary-expr",
		"call-or-conversion-provisional+typed-ident-runtime-use",
		"call-or-conversion-provisional+typed-ident-runtime-use",
		"literal",
		"call-or-conversion-provisional+typed-ident-runtime-use",
		"call-or-conversion-provisional+typed-ident-runtime-use",
		"literal",
		"return+typed-ident-runtime-use",
	}
	if len(candidate.overlay.LineIDs) != len(wantRoles) {
		t.Fatalf("line-value role inventory length = %d, want %d: %#v", len(candidate.overlay.LineIDs), len(wantRoles), candidate.overlay.LineIDs)
	}
	for index, id := range candidate.overlay.LineIDs {
		if id.File != "fixture.go" || id.Line != wantLines[index] || id.Role != wantRoles[index] {
			t.Fatalf("line-value ID[%d] = %#v, want fixture.go:%d role %q", index, id, wantLines[index], wantRoles[index])
		}
	}
	cases := []struct {
		name  string
		lines []int
	}{
		{name: "TestBuildLow", lines: []int{10, 14, 16, 17, 18, 21, 22, 23, 26}},
		{name: "TestBuildWide", lines: []int{10, 14, 16, 17, 18, 21, 22, 23, 26}},
		{name: "TestFirstCallbackPanic", lines: []int{14, 16, 17}},
		{name: "TestSecondCallbackPanic", lines: []int{10, 14, 16, 17, 18, 21, 22}},
	}
	for index, runCase := range cases {
		runOriginalFixtureTest(t, candidate, runCase.name)
		artifact := runRangeFixtureTest(t, candidate, runCase.name, 300+index)
		assertRangeHits(t, artifact, candidate.overlay, runCase.lines, nil)
	}
}

func TestKeyedFieldValueFixtureInventoryAndRuntimeHits(t *testing.T) {
	candidate := compileRangeFixture(t, "line-fields")
	wantIDs := []LineID{
		{File: "fixture.go", Line: 14, Role: "call-or-conversion-provisional+composite-literal+return+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 15, Role: "call-or-conversion-provisional+literal+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 16, Role: "selector-access+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 17, Role: "binary-expr+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 21, Role: "return+typed-ident-runtime-use"},
	}
	wantLines := []int{14, 15, 16, 17, 21}
	assertRangeInventory(t, candidate, wantLines, nil)
	if !reflect.DeepEqual(candidate.overlay.LineIDs, wantIDs) {
		t.Fatalf("keyed-field raw line IDs = %#v, want %#v", candidate.overlay.LineIDs, wantIDs)
	}
	if len(candidate.overlay.BranchIDs) != 0 {
		t.Fatalf("keyed-field fixture unexpectedly has C1 branches: %#v", candidate.overlay.BranchIDs)
	}
	seen := map[int]bool{}
	for _, id := range candidate.overlay.LineIDs {
		if id.File != "fixture.go" || seen[id.Line] {
			t.Fatalf("unexpected or duplicate keyed-field raw line ID: %#v", id)
		}
		seen[id.Line] = true
	}
	if len(seen) != 5 {
		t.Fatalf("keyed-field raw line inventory = %#v, want five unique lines", candidate.overlay.LineIDs)
	}
	cases := []struct {
		name  string
		lines []int
	}{
		{name: "TestFieldValues", lines: []int{14, 15, 16, 17, 21}},
		{name: "TestSameLinePanicFrontier", lines: []int{14, 15}},
		{name: "TestSelectorPanicFrontier", lines: []int{14, 15, 16}},
	}
	for index, runCase := range cases {
		runOriginalFixtureTest(t, candidate, runCase.name)
		artifact := runRangeFixtureTest(t, candidate, runCase.name, 500+index)
		assertRangeHits(t, artifact, candidate.overlay, runCase.lines, nil)
	}
}

func TestKeyedNamedLimitsValueFixtureInventoryAndRuntimeHits(t *testing.T) {
	candidate := compileRangeFixture(t, "line-field-limits")
	wantIDs := []LineID{
		{File: "fixture.go", Line: 9, Role: "call-or-conversion-provisional+composite-literal+return+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 10, Role: "call-or-conversion-provisional+selector-access+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 15, Role: "return+typed-ident-runtime-use"},
	}
	if !reflect.DeepEqual(candidate.overlay.LineIDs, wantIDs) {
		t.Fatalf("named-Limits raw line IDs = %#v, want %#v", candidate.overlay.LineIDs, wantIDs)
	}
	if len(candidate.overlay.BranchIDs) != 0 {
		t.Fatalf("named-Limits fixture unexpectedly has C1 branches: %#v", candidate.overlay.BranchIDs)
	}
	assertNamedLimitsSourceOffsets(t, candidate.root)
	cases := []struct {
		name  string
		lines []int
	}{
		{name: "TestFieldValueAndLaterCall", lines: []int{9, 10, 15}},
		{name: "TestLaterFieldPanic", lines: []int{9, 10}},
	}
	for index, runCase := range cases {
		runOriginalFixtureTest(t, candidate, runCase.name)
		artifact := runRangeFixtureTest(t, candidate, runCase.name, 900+index)
		assertRangeHits(t, artifact, candidate.overlay, runCase.lines, nil)
	}
}

func assertNamedLimitsSourceOffsets(t *testing.T, root string) {
	t.Helper()
	source, err := os.ReadFile(filepath.Join(root, "fixture.go"))
	if err != nil {
		t.Fatal(err)
	}
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "fixture.go", source, parser.AllErrors)
	if err != nil {
		t.Fatal(err)
	}
	var returnOffsets []int
	var selectorOffset = -1
	ast.Inspect(file, func(node ast.Node) bool {
		switch item := node.(type) {
		case *ast.ReturnStmt:
			returnOffsets = append(returnOffsets, fset.Position(item.Pos()).Offset)
		case *ast.SelectorExpr:
			if item.Sel.Name == "MaxEvents" {
				if ident, ok := item.X.(*ast.Ident); ok && ident.Name == "limits" {
					selectorOffset = fset.Position(item.Pos()).Offset
				}
			}
		}
		return true
	})
	if !reflect.DeepEqual(returnOffsets, []int{146, 277}) || selectorOffset != 187 {
		t.Fatalf("named-Limits source offsets = returns %v selector %d, want returns [146 277] selector 187", returnOffsets, selectorOffset)
	}
}

func TestKeyedNamedLimitsNestedReceiverCompilesThenPlannerRefuses(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", "line-field-limits-reject-nested"))
	if err != nil {
		t.Fatal(err)
	}
	work := scratchTempDir(t, "line-field-limits-nested-original-")
	original := filepath.Join(work, "fixture.original.test")
	goBin := testGoBinary(t)
	env := testChildEnvironment(t, "linux", "amd64", work)
	compile := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
		Path: goBin, Args: []string{"test", "-c", "-o", original}, Dir: root,
		Env: env, Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	})
	if !compile.Started || compile.ExitCode != 0 || compile.StartErr != nil || compile.WaitErr != nil || compile.CleanupErr != nil {
		t.Fatalf("compile original nested-selector fixture: %#v\n%s", compile, compile.Stderr)
	}
	run := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
		Path: original, Args: []string{"-test.run=^TestRun$", "-test.v"}, Dir: root,
		Env: env, Timeout: 30 * time.Second, OutputLimit: 4 << 20,
	})
	if !run.Started || run.ExitCode != 0 || run.StartErr != nil || run.WaitErr != nil || run.CleanupErr != nil || !bytes.Contains(run.Stdout, []byte("--- PASS: TestRun")) {
		t.Fatalf("original nested-selector test did not pass: %#v\nstdout=%s\nstderr=%s", run, run.Stdout, run.Stderr)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	inputs, err := ReadFixtureInputs(rootFS)
	if err != nil {
		_ = rootFS.Close()
		t.Fatal(err)
	}
	inputSHA := DigestFixtureInputs(inputs)
	overlay, overlayErr := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/line-field-limits-reject-nested", inputSHA)
	closeErr := rootFS.Close()
	if overlayErr == nil || !strings.HasSuffix(overlayErr.Error(), "continued keyed selector receiver must be a plain checked variable") {
		t.Fatalf("nested selector refusal = %v, want K2 direct-receiver diagnostic", overlayErr)
	}
	if closeErr != nil {
		t.Fatalf("close nested-selector root: %v", closeErr)
	}
	if overlay.Complete || overlay.Measured || len(overlay.Overlay) != 0 {
		t.Fatalf("nested selector refusal returned emitted/qualified overlay: %#v", overlay)
	}
}

func TestKeyedNamedLimitsAliasRefusesAfterValidTypecheck(t *testing.T) {
	const source = `package fixture

type Limits struct { MaxEvents uint64 }
type limitsAlias = Limits
var aliased limitsAlias
func decode(value Limits) Limits { return value }
func build() Limits {
    return decode(Limits{
        MaxEvents:
            aliased.MaxEvents,
    })
}
`
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "fixture.go", source, parser.AllErrors)
	if err != nil {
		t.Fatal(err)
	}
	info := &types.Info{Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object), Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object), Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance)}
	config := types.Config{}
	if _, err := config.Check(fixtureModulePath+"/k2-alias", fset, []*ast.File{file}, info); err != nil {
		t.Fatalf("valid alias receiver did not typecheck: %v", err)
	}
	var selected *ast.SelectorExpr
	ast.Inspect(file, func(node ast.Node) bool {
		if item, ok := node.(*ast.SelectorExpr); ok && item.Sel.Name == "MaxEvents" {
			selected = item
		}
		return true
	})
	if selected == nil {
		t.Fatal("typed alias selector candidate not found")
	}
	receiver, ok := selected.X.(*ast.Ident)
	if !ok {
		t.Fatalf("alias selector receiver has unexpected AST shape %T", selected.X)
	}
	variable, ok := info.Uses[receiver].(*types.Var)
	if !ok {
		t.Fatalf("alias receiver object has unexpected type %T", info.Uses[receiver])
	}
	if _, ok := variable.Type().(*types.Alias); !ok {
		t.Fatalf("Go type checker did not preserve alias identity: %T %v", variable.Type(), variable.Type())
	}
	inventory := AnalyzeParsedSource("fixture.go", []byte(source), fset, file, info)
	instrumented, err := instrumentFixtureSource([]byte(source), fset, file, inventory, info)
	if err == nil || !strings.Contains(err.Error(), "continued keyed selector receiver or field type is outside the bounded fixture") {
		t.Fatalf("typed alias selector refusal = %v, instrumented=%q", err, instrumented)
	}
	if instrumented != "" {
		t.Fatalf("typed alias refusal emitted source: %q", instrumented)
	}
}

func TestKeyedNamedLimitsPointerAndGenericFormsRefuseAfterValidTypecheck(t *testing.T) {
	cases := []struct {
		name   string
		source string
	}{
		{
			name: "pointer",
			source: `package fixture

type Limits struct { MaxEvents uint64 }
var limits *Limits
func decode(value Limits) Limits { return value }
func build() Limits {
    return decode(Limits{
        MaxEvents:
            limits.MaxEvents,
    })
}
`,
		},
		{
			name: "generic",
			source: `package fixture

type Limits[T any] struct { MaxEvents uint64 }
var limits Limits[int]
func decode(value Limits[int]) Limits[int] { return value }
func build() Limits[int] {
    return decode(Limits[int]{
        MaxEvents:
            limits.MaxEvents,
    })
}
`,
		},
	}
	for _, item := range cases {
		t.Run(item.name, func(t *testing.T) {
			fset := token.NewFileSet()
			file, err := parser.ParseFile(fset, "fixture.go", item.source, parser.AllErrors)
			if err != nil {
				t.Fatalf("valid %s receiver source did not parse: %v", item.name, err)
			}
			info := &types.Info{Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object), Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object), Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance)}
			config := types.Config{}
			if _, err := config.Check(fixtureModulePath+"/k2-unsupported-"+item.name, fset, []*ast.File{file}, info); err != nil {
				t.Fatalf("valid %s receiver source did not typecheck: %v", item.name, err)
			}
			inventory := AnalyzeParsedSource("fixture.go", []byte(item.source), fset, file, info)
			instrumented, err := instrumentFixtureSource([]byte(item.source), fset, file, inventory, info)
			if err == nil || !strings.Contains(err.Error(), "continued keyed selector receiver or field type is outside the bounded fixture") {
				t.Fatalf("%s receiver refusal = %v, instrumented=%q", item.name, err, instrumented)
			}
			if instrumented != "" {
				t.Fatalf("%s receiver refusal emitted source: %q", item.name, instrumented)
			}
		})
	}
}

func TestKeyedNamedLimitsCompiledMutantsFailHandwrittenOracles(t *testing.T) {
	candidate := compileRangeFixture(t, "line-field-limits")
	lineIndex := -1
	for index, id := range candidate.overlay.LineIDs {
		if id.File == "fixture.go" && id.Line == 10 {
			lineIndex = index
		}
	}
	if lineIndex < 0 {
		t.Fatal("named-Limits shared line 10 ID missing")
	}
	originalSource := candidate.overlay.Overlay[filepath.Join(candidate.root, "fixture.go")]
	needle := "covLine(" + strconv.Itoa(lineIndex) + "); return (limits.MaxEvents)"
	if strings.Count(originalSource, needle) != 1 {
		t.Fatalf("named-Limits selector wrapper not unique in generated source: %q", needle)
	}
	mutants := []struct {
		name   string
		source string
	}{
		{
			name:   "drop-shared-line-10-probe",
			source: strings.Replace(originalSource, "covLine("+strconv.Itoa(lineIndex)+"); ", "", 1),
		},
		{
			name: "narrow-Limits-field-through-temp",
			source: strings.Replace(originalSource, needle,
				"covLine("+strconv.Itoa(lineIndex)+"); temp := limits.MaxEvents; return uint64(uint32(temp))", 1),
		},
	}
	for index, mutant := range mutants {
		t.Run(mutant.name, func(t *testing.T) {
			binary, work := compileLineOverlayMutation(t, candidate, mutant.name, mutant.source)
			artifact, output := runLineOverlayMutation(t, candidate, binary, work, "TestFieldValueAndLaterCall", 950+index)
			if mutant.name == "drop-shared-line-10-probe" {
				if artifact.TestStatus != 0 {
					t.Fatalf("drop-probe mutant changed fixture test status: %s", output)
				}
				if got := hitLineNumbers(artifact, candidate.overlay); !equalLineNumbers(got, []int{9, 15}) {
					t.Fatalf("compiled drop-probe mutant hit set = %v, want [9 15]", got)
				}
			} else {
				if artifact.TestStatus == 0 || !strings.Contains(output, "MaxEvents:0") {
					t.Fatalf("compiled narrowing mutant did not fail wide field-value assertion: status=%d output=%s", artifact.TestStatus, output)
				}
			}
		})
	}
}

func TestKeyedFieldCompiledMutantsFailHandwrittenOracles(t *testing.T) {
	candidate := compileRangeFixture(t, "line-fields")
	lineIndex := func(line int) int {
		for index, id := range candidate.overlay.LineIDs {
			if id.File == "fixture.go" && id.Line == line {
				return index
			}
		}
		t.Fatalf("line ID for fixture.go:%d missing", line)
		return -1
	}
	removeProbe := func(line int) func(string, []LineID) (string, error) {
		return func(source string, _ []LineID) (string, error) {
			needle := "covLine(" + strconv.Itoa(lineIndex(line)) + ");"
			if strings.Count(source, needle) != 1 {
				return "", fmt.Errorf("line %d probe token count is not one", line)
			}
			return strings.Replace(source, needle, "", 1), nil
		}
	}
	moveSelectorAfterRead := func(source string, _ []LineID) (string, error) {
		old := "covLine(" + strconv.Itoa(lineIndex(16)) + "); return (source.MaxSentinel)"
		new := "value := (source.MaxSentinel); covLine(" + strconv.Itoa(lineIndex(16)) + "); return value"
		if strings.Count(source, old) != 1 {
			return "", errors.New("selector line probe wrapper text is not unique")
		}
		return strings.Replace(source, old, new, 1), nil
	}
	narrowFirstValue := func(source string, _ []LineID) (string, error) {
		old := "covLine(" + strconv.Itoa(lineIndex(15)) + "); return (frameLimit)"
		new := "covLine(" + strconv.Itoa(lineIndex(15)) + "); temp := frameLimit; return uint64(uint32(temp))"
		if strings.Count(source, old) != 1 {
			return "", errors.New("wide identifier line probe wrapper text is not unique")
		}
		return strings.Replace(source, old, new, 1), nil
	}
	tests := []struct {
		name             string
		testName         string
		mutate           func(string, []LineID) (string, error)
		wantOriginalHits []int
		wantMutantHits   []int
		wantFailure      string
	}{
		{name: "drop-shared-line-probe", testName: "TestSameLinePanicFrontier", mutate: removeProbe(15), wantOriginalHits: []int{14, 15}, wantMutantHits: []int{14}},
		{name: "move-selector-probe-after-read", testName: "TestSelectorPanicFrontier", mutate: moveSelectorAfterRead, wantOriginalHits: []int{14, 15, 16}, wantMutantHits: []int{14, 15}},
		{name: "narrow-typed-identifier-through-temp", testName: "TestFieldValues", mutate: narrowFirstValue, wantFailure: "got="},
		{name: "drop-subtraction-probe", testName: "TestFieldValues", mutate: removeProbe(17), wantOriginalHits: []int{14, 15, 16, 17, 21}, wantMutantHits: []int{14, 15, 16, 21}},
	}
	for index, item := range tests {
		t.Run(item.name, func(t *testing.T) {
			mutantSource := candidate.overlay.Overlay[filepath.Join(candidate.root, "fixture.go")]
			mutantSource, err := item.mutate(mutantSource, candidate.overlay.LineIDs)
			if err != nil {
				t.Fatal(err)
			}
			binary, work := compileLineOverlayMutation(t, candidate, item.name, mutantSource)
			artifact, output := runLineOverlayMutation(t, candidate, binary, work, item.testName, 600+index)
			if item.wantFailure != "" {
				if artifact.TestStatus == 0 || !strings.Contains(output, item.wantFailure) {
					t.Fatalf("mutant did not fail the named wide-value assertion: status=%d output=%s", artifact.TestStatus, output)
				}
				return
			}
			if artifact.TestStatus != 0 {
				t.Fatalf("hitset mutant unexpectedly changed the test result: status=%d output=%s", artifact.TestStatus, output)
			}
			got := hitLineNumbers(artifact, candidate.overlay)
			if equalLineNumbers(got, item.wantOriginalHits) {
				t.Fatalf("compiled mutant survived the handwritten hitset oracle: %v", got)
			}
			if !equalLineNumbers(got, item.wantMutantHits) {
				t.Fatalf("mutant hitset = %v, want named missing-probe result %v", got, item.wantMutantHits)
			}
			t.Logf("compiled and ran mutant: generated fixture.go sha256=%s test=%s hit_lines=%v", sha256Hex([]byte(mutantSource)), item.testName, got)
		})
	}
}

func TestPositionalStructContinuationCompilesThenPlannerRefuses(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", "line-field-reject-positional"))
	if err != nil {
		t.Fatal(err)
	}
	work := scratchTempDir(t, "line-field-positional-original-")
	original := filepath.Join(work, "fixture.original.test")
	goBin := testGoBinary(t)
	env := testChildEnvironment(t, "linux", "amd64", work)
	compileSpec := CommandSpec{
		Path: goBin, Args: []string{"test", "-c", "-o", original}, Dir: root,
		Env: env, Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	}
	compile := (NativeCommandRunner{}).Run(context.Background(), compileSpec)
	if !compile.Started || compile.ExitCode != 0 || compile.StartErr != nil || compile.WaitErr != nil || compile.CleanupErr != nil {
		t.Fatalf("compile original positional fixture: %#v\n%s", compile, compile.Stderr)
	}
	runSpec := CommandSpec{
		Path: original, Args: []string{"-test.run=^TestRun$", "-test.v"}, Dir: root,
		Env: env, Timeout: 30 * time.Second, OutputLimit: 4 << 20,
	}
	run := (NativeCommandRunner{}).Run(context.Background(), runSpec)
	if !run.Started || run.ExitCode != 0 || run.StartErr != nil || run.WaitErr != nil || run.CleanupErr != nil || !bytes.Contains(run.Stdout, []byte("--- PASS: TestRun")) {
		t.Fatalf("original positional fixture did not pass: %#v\nstdout=%s\nstderr=%s", run, run.Stdout, run.Stderr)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	inputs, err := ReadFixtureInputs(rootFS)
	if err != nil {
		if closeErr := rootFS.Close(); closeErr != nil {
			t.Errorf("close positional fixture root after input failure: %v", closeErr)
		}
		t.Fatal(err)
	}
	inputSHA := DigestFixtureInputs(inputs)
	overlay, overlayErr := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/line-field-reject-positional", inputSHA)
	closeErr := rootFS.Close()
	if overlayErr == nil || overlayErr.Error() != "unsupported continued composite value: positional struct literal" {
		t.Fatalf("positional fixture refusal = %v, want keyed-field planner diagnostic", overlayErr)
	}
	if closeErr != nil {
		t.Fatalf("close positional fixture root: %v", closeErr)
	}
	if overlay.Complete || overlay.Measured || len(overlay.Overlay) != 0 {
		t.Fatalf("positional fixture refusal returned an overlay: %#v", overlay)
	}
}

func TestSameLineFirstCallAndLiteralRemainOutsidePhaseK(t *testing.T) {
	for _, candidate := range []struct {
		name  string
		value string
	}{
		{name: "call", value: "step()"},
		{name: "literal", value: "1"},
	} {
		t.Run(candidate.name, func(t *testing.T) {
			source := []byte("package fixture\n\ntype limits struct { MaxBytes uint64 }\n\nfunc step() uint64 { return 1 }\n\nfunc build() limits {\n    return limits{\n        MaxBytes: " + candidate.value + ",\n    }\n}\n")
			fset := token.NewFileSet()
			file, err := parser.ParseFile(fset, "fixture.go", source, parser.AllErrors)
			if err != nil {
				t.Fatal(err)
			}
			info := &types.Info{Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object), Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object), Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance)}
			config := types.Config{}
			if _, err := config.Check(fixtureModulePath+"/phase-k-inmemory", fset, []*ast.File{file}, info); err != nil {
				t.Fatalf("valid-Go same-line case did not type-check: %v", err)
			}
			inventory := AnalyzeParsedSource("fixture.go", source, fset, file, info)
			instrumented, err := instrumentFixtureSource(source, fset, file, inventory, info)
			if err == nil || err.Error() != "runtime line 9: unsupported continued keyed struct value" {
				t.Fatalf("same-line first %s refusal = %v, instrumented=%q", candidate.name, err, instrumented)
			}
			if instrumented != "" {
				t.Fatalf("refused same-line first %s returned emitted source", candidate.name)
			}
		})
	}
}

func TestKeyedFieldKContextShapeRefusals(t *testing.T) {
	const prefix = `package fixture

type limits struct { MaxSentinel uint64; MaxRemaining uint64 }
var source limits
func decode(value limits) limits { return value }
`
	cases := []struct {
		name      string
		source    string
		wantError string
	}{
		{
			name: "call-return-selector",
			source: prefix + `func getLimits() *limits { return &source }
func build() limits { return decode(limits{
    MaxSentinel:
        getLimits().MaxSentinel,
}) }
`,
			wantError: "continued keyed selector receiver must be a plain checked variable",
		},
		{
			name: "type-assertion-selector",
			source: prefix + `func getAny() any { return &source }
func build() limits { return decode(limits{
    MaxSentinel:
        getAny().(*limits).MaxSentinel,
}) }
`,
			wantError: "continued keyed selector receiver must be a plain checked variable",
		},
		{
			name: "call-bearing-binary",
			source: prefix + `func next() uint64 { return 1 }
func build(max, used uint64) limits { return decode(limits{
    MaxRemaining:
        next() - used,
}) }
`,
			wantError: "continued keyed binary operands must be plain checked uint64 variables",
		},
		{
			name: "assertion-bearing-binary",
			source: prefix + `func build(max, used uint64) limits { return decode(limits{
    MaxRemaining:
        any(max).(uint64) - used,
}) }
`,
			wantError: "continued keyed binary operands must be plain checked uint64 variables",
		},
		{
			name: "generic-ancestor",
			source: `package fixture

type limits struct { MaxRemaining uint64 }
func decodeGeneric[T any](value T) T { return value }
func build(max, used uint64) limits { return decodeGeneric(limits{
    MaxRemaining:
        max - used,
}) }
`,
			wantError: "generic call context is unsupported for continued-expression wrapping",
		},
	}
	for _, item := range cases {
		t.Run(item.name, func(t *testing.T) {
			source := []byte(item.source)
			fset := token.NewFileSet()
			file, err := parser.ParseFile(fset, "fixture.go", source, parser.AllErrors)
			if err != nil {
				t.Fatalf("witness did not parse: %v", err)
			}
			info := &types.Info{Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object), Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object), Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance)}
			config := types.Config{}
			if _, err := config.Check(fixtureModulePath+"/phase-k-refusal-"+item.name, fset, []*ast.File{file}, info); err != nil {
				t.Fatalf("valid-Go witness did not type-check: %v", err)
			}
			inventory := AnalyzeParsedSource("fixture.go", source, fset, file, info)
			instrumented, err := instrumentFixtureSource(source, fset, file, inventory, info)
			if err == nil || !strings.HasSuffix(err.Error(), item.wantError) {
				t.Fatalf("planner refusal = %v, want %q (output=%q)", err, item.wantError, instrumented)
			}
			if instrumented != "" {
				t.Fatalf("refusal returned partially emitted source: %q", instrumented)
			}
		})
	}
}

type lineOverlayMutation struct {
	name        string
	testName    string
	mutate      func(string, []LineID) (string, error)
	missingLine []int
	wantStatus  int
	wantFailure string
}

func TestLineValueCompiledMutantsFailHandwrittenOracles(t *testing.T) {
	candidate := compileRangeFixture(t, "line-values")
	lineIndex := func(line int) int {
		for index, id := range candidate.overlay.LineIDs {
			if id.Line == line {
				return index
			}
		}
		t.Fatalf("line ID for fixture.go:%d missing", line)
		return -1
	}
	removeLines := func(lines ...int) func(string, []LineID) (string, error) {
		return func(source string, ids []LineID) (string, error) {
			for _, line := range lines {
				index := lineIndex(line)
				needle := "covLine(" + strconv.Itoa(index) + ");"
				if strings.Count(source, needle) != 1 {
					return "", fmt.Errorf("line %d probe token count is not one", line)
				}
				source = strings.Replace(source, needle, "", 1)
			}
			return source, nil
		}
	}
	moveFirstProbeAfterEval := func(source string, _ []LineID) (string, error) {
		old := "covLine(" + strconv.Itoa(lineIndex(17)) + "); return (first())"
		new := "value := (first()); covLine(" + strconv.Itoa(lineIndex(17)) + "); return value"
		if strings.Count(source, old) != 1 {
			return "", errors.New("line 17 wrapper text is not unique")
		}
		return strings.Replace(source, old, new, 1), nil
	}
	narrowCallbacks := func(source string, _ []LineID) (string, error) {
		firstOld, firstNew := "return (first())", "return (Count(uint32(first())))"
		secondOld, secondNew := "return (second())", "return (Count(uint32(second())))"
		if strings.Count(source, firstOld) != 1 || strings.Count(source, secondOld) != 1 {
			return "", errors.New("callback wrapper text is not unique")
		}
		source = strings.Replace(source, firstOld, firstNew, 1)
		return strings.Replace(source, secondOld, secondNew, 1), nil
	}
	allLines := []int{10, 14, 16, 17, 18, 21, 22, 23, 26}
	mutations := []lineOverlayMutation{
		{name: "drop-call-entry-16-21", testName: "TestBuildLow", mutate: removeLines(16, 21), missingLine: []int{16, 21}},
		{name: "drop-callback-entry-17-22", testName: "TestBuildLow", mutate: removeLines(17, 22), missingLine: []int{17, 22}},
		{name: "drop-runtime-constant-entry-18-23", testName: "TestBuildLow", mutate: removeLines(18, 23), missingLine: []int{18, 23}},
		{name: "move-line-17-after-callback", testName: "TestFirstCallbackPanic", mutate: moveFirstProbeAfterEval, missingLine: []int{17}},
		{name: "narrow-both-callback-results", testName: "TestBuildWide", mutate: narrowCallbacks, wantStatus: 1, wantFailure: "wide Build result"},
	}
	for index, mutation := range mutations {
		t.Run(mutation.name, func(t *testing.T) {
			mutantSource := candidate.overlay.Overlay[filepath.Join(candidate.root, "fixture.go")]
			mutantSource, err := mutation.mutate(mutantSource, candidate.overlay.LineIDs)
			if err != nil {
				t.Fatal(err)
			}
			binary, mutantWork := compileLineOverlayMutation(t, candidate, mutation.name, mutantSource)
			artifact, output := runLineOverlayMutation(t, candidate, binary, mutantWork, mutation.testName, 400+index)
			if artifact.TestStatus != mutation.wantStatus {
				t.Fatalf("mutant test status = %d, want %d; output=%s", artifact.TestStatus, mutation.wantStatus, output)
			}
			if mutation.wantFailure != "" && !strings.Contains(output, mutation.wantFailure) {
				t.Fatalf("mutant did not reach expected value assertion %q; output=%s", mutation.wantFailure, output)
			}
			if mutation.wantFailure == "" {
				baseline := allLines
				if mutation.testName == "TestFirstCallbackPanic" {
					baseline = []int{14, 16, 17}
				}
				actual := make([]int, 0, len(artifact.Lines))
				for index, hit := range artifact.Lines {
					if hit == 1 {
						actual = append(actual, candidate.overlay.LineIDs[index].Line)
					}
				}
				wantAfterMutation := make([]int, 0, len(baseline)-len(mutation.missingLine))
				for _, line := range baseline {
					missing := false
					for _, dropped := range mutation.missingLine {
						missing = missing || line == dropped
					}
					if !missing {
						wantAfterMutation = append(wantAfterMutation, line)
					}
				}
				if equalLineNumbers(actual, baseline) {
					t.Fatalf("compiled mutant survived the original handwritten hitset oracle: %v", actual)
				}
				if !equalLineNumbers(actual, wantAfterMutation) {
					t.Fatalf("mutant failed for an unexpected hitset: got %v, expected original oracle to miss only %v (result %v)", actual, mutation.missingLine, wantAfterMutation)
				}
			}
			lineDigest := sha256.Sum256([]byte(mutantSource))
			t.Logf("compiled and ran mutant; generated fixture.go sha256=%x; source-test=%s; status=%d; expectedMissingLines=%v; expectedFailure=%q", lineDigest, mutation.testName, artifact.TestStatus, mutation.missingLine, mutation.wantFailure)
		})
	}
}

func equalLineNumbers(left, right []int) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}

func compileLineOverlayMutation(t *testing.T, candidate *rangeFixtureCandidate, name, mutantSource string) (string, string) {
	t.Helper()
	work := scratchTempDir(t, "line-mutant-build-")
	replacements := make(map[string]string, len(candidate.overlay.Overlay))
	for target, body := range candidate.overlay.Overlay {
		if target == filepath.Join(candidate.root, "fixture.go") {
			body = mutantSource
		}
		generated := filepath.Join(work, filepath.Base(target)+".generated.go")
		if err := os.WriteFile(generated, []byte(body), 0o600); err != nil {
			t.Fatal(err)
		}
		replacements[target] = generated
	}
	encoded, err := json.Marshal(struct {
		Replace map[string]string `json:"Replace"`
	}{Replace: replacements})
	if err != nil {
		t.Fatal(err)
	}
	overlayPath := filepath.Join(work, "overlay.json")
	if err := os.WriteFile(overlayPath, encoded, 0o600); err != nil {
		t.Fatal(err)
	}
	binary := filepath.Join(work, "fixture.test")
	compileSpec := CommandSpec{
		Path: testGoBinary(t), Args: []string{"test", "-c", "-overlay", overlayPath, "-o", binary}, Dir: candidate.root,
		Env: testChildEnvironment(t, "linux", "amd64", work), Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	}
	logLineFixtureCommand(t, "compile mutated overlay", compileSpec)
	t.Logf("mutated overlay material: fixture.go sha256=%s overlay-json=%q overlay-json-sha256=%s binary=%q", sha256Hex([]byte(mutantSource)), overlayPath, sha256Hex(encoded), binary)
	compile := (NativeCommandRunner{}).Run(context.Background(), compileSpec)
	if !compile.Started || compile.ExitCode != 0 || compile.StartErr != nil || compile.WaitErr != nil || compile.CleanupErr != nil {
		t.Fatalf("compile line mutant %s: %#v\nstdout=%s\nstderr=%s", name, compile, compile.Stdout, compile.Stderr)
	}
	return binary, work
}

func runLineOverlayMutation(t *testing.T, candidate *rangeFixtureCandidate, binary, work, testName string, serial int) (rangeFixtureArtifact, string) {
	t.Helper()
	runID := "line-mutant-run-" + strconv.Itoa(serial)
	run, err := candidate.parentRoot.CreateRun(runID)
	if err != nil {
		t.Fatal(err)
	}
	identity, err := InspectExecutable(binary)
	if err != nil {
		_ = run.Close()
		t.Fatal(err)
	}
	binding, err := NewRunArtifactBinding(run, runID, candidate.sourceSHA, "linux/amd64", "go1.26.1", identity)
	if err != nil {
		_ = run.Close()
		t.Fatal(err)
	}
	commandSpec := CommandSpec{
		Path: binary, Args: []string{"-test.run=^" + testName + "$", "-test.v"}, Dir: candidate.root,
		Env: testChildEnvironment(t, "linux", "amd64", work), Timeout: 30 * time.Second, OutputLimit: 4 << 20, Artifact: binding,
	}
	logLineFixtureCommand(t, "run mutated overlay test", commandSpec)
	t.Logf("mutated child binding: run_id=%q run_dir=%q source_sha=%s binary=%q binary_sha=%s", runID, run.(*nativeArtifactRun).root, candidate.sourceSHA, binary, identity.SHA256)
	result := (NativeCommandRunner{}).Run(context.Background(), commandSpec)
	if !result.Started || result.StartErr != nil || result.WaitErr != nil || result.CleanupErr != nil || result.ArtifactStatusErr != nil {
		_ = run.Close()
		t.Fatalf("run line mutant %s: %#v\nstdout=%s\nstderr=%s", testName, result, result.Stdout, result.Stderr)
	}
	var artifact rangeFixtureArtifact
	if result.ExitCode == 0 {
		if _, err := ValidateChildArtifactStatus(result, binding); err != nil {
			_ = run.Close()
			t.Fatalf("successful line mutant child status: %v", err)
		}
		read := ReadSnapshot(run.Reader(), "snapshot.json", 1<<20)
		closeErr := run.Close()
		if read.Err != nil || closeErr != nil {
			t.Fatalf("read/close line mutant snapshot: read=%v close=%v", read.Err, closeErr)
		}
		if err := json.Unmarshal(read.Bytes, &artifact); err != nil {
			t.Fatal(err)
		}
	} else {
		// A nonzero child status is invalid and is never registered as a
		// qualifying snapshot. Inspect only the bounded received status record
		// to prove the intended child assertion failed.
		var status ChildArtifactStatus
		if err := json.Unmarshal(result.ArtifactStatus, &status); err != nil {
			_ = run.Close()
			t.Fatalf("decode expected failing-mutant status: %v", err)
		}
		if status.ReportedMRunStatus == nil {
			_ = run.Close()
			t.Fatal("failing mutant did not report a test status")
		}
		artifact = rangeFixtureArtifact{RunID: status.RunID, SourceSHA: status.SourceSHA, TestStatus: *status.ReportedMRunStatus}
		if closeErr := run.Close(); closeErr != nil {
			t.Fatal(closeErr)
		}
	}
	if artifact.RunID != runID || artifact.SourceSHA != candidate.sourceSHA || artifact.TestStatus != result.ExitCode {
		t.Fatalf("mutant artifact/process status mismatch: artifact=%#v process=%#v", artifact, result)
	}
	return artifact, string(result.Stdout) + string(result.Stderr)
}

func TestLineTupleFixtureCompilesRunsThenPlannerRefuses(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", "line-tuple"))
	if err != nil {
		t.Fatal(err)
	}
	work := scratchTempDir(t, "line-tuple-original-")
	original := filepath.Join(work, "fixture.original.test")
	goBin := testGoBinary(t)
	env := testChildEnvironment(t, "linux", "amd64", work)
	sourceInputs, inputErr := os.ReadFile(filepath.Join(root, "fixture.go"))
	if inputErr != nil {
		t.Fatal(inputErr)
	}
	t.Logf("tuple fixture inputs: fixture.go sha256=%s bytes=%d", sha256Hex(sourceInputs), len(sourceInputs))
	compileSpec := CommandSpec{
		Path: goBin, Args: []string{"test", "-c", "-o", original}, Dir: root,
		Env: env, Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	}
	logLineFixtureCommand(t, "compile original tuple fixture", compileSpec)
	compile := (NativeCommandRunner{}).Run(context.Background(), compileSpec)
	if !compile.Started || compile.ExitCode != 0 || compile.StartErr != nil || compile.WaitErr != nil || compile.CleanupErr != nil {
		t.Fatalf("compile original tuple fixture: %#v\n%s", compile, compile.Stderr)
	}
	runSpec := CommandSpec{
		Path: original, Args: []string{"-test.run=^TestTuple$", "-test.v"}, Dir: root,
		Env: env, Timeout: 30 * time.Second, OutputLimit: 4 << 20,
	}
	logLineFixtureCommand(t, "run original tuple test", runSpec)
	run := (NativeCommandRunner{}).Run(context.Background(), runSpec)
	if !run.Started || run.ExitCode != 0 || run.StartErr != nil || run.WaitErr != nil || run.CleanupErr != nil || !bytes.Contains(run.Stdout, []byte("--- PASS: TestTuple")) {
		t.Fatalf("original tuple test did not pass: %#v\nstdout=%s\nstderr=%s", run, run.Stdout, run.Stderr)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	inputs, readErr := ReadFixtureInputs(rootFS)
	if readErr != nil {
		_ = rootFS.Close()
		t.Fatal(readErr)
	}
	logFixtureInputHashes(t, "line-tuple", inputs, DigestFixtureInputs(inputs))
	overlay, overlayErr := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/line-tuple", DigestFixtureInputs(inputs))
	closeErr := rootFS.Close()
	if closeErr != nil {
		t.Fatal(closeErr)
	}
	if overlayErr == nil || !strings.Contains(overlayErr.Error(), "tuple-valued continuation expression is unsupported") {
		t.Fatalf("tuple-specific planner refusal missing: overlay=%#v err=%v", overlay, overlayErr)
	}
	if overlay.Overlay != nil {
		t.Fatalf("tuple refusal returned overlay output: %#v", overlay.Overlay)
	}
	t.Logf("tuple planner refusal: %q", overlayErr)
}

func logLineFixtureCommand(t *testing.T, label string, spec CommandSpec) {
	t.Helper()
	t.Logf("%s argv=%q dir=%q env=%q timeout=%s output_limit=%d", label, append([]string{spec.Path}, spec.Args...), spec.Dir, spec.Env, spec.Timeout, spec.OutputLimit)
}

func logFixtureInputHashes(t *testing.T, name string, inputs map[string][]byte, sourceSHA string) {
	t.Helper()
	names := make([]string, 0, len(inputs))
	for filename := range inputs {
		names = append(names, filename)
	}
	sort.Strings(names)
	for _, filename := range names {
		body := inputs[filename]
		t.Logf("fixture %s input %s bytes=%d sha256=%s", name, filename, len(body), sha256Hex(body))
	}
	t.Logf("fixture %s complete input digest=%s", name, sourceSHA)
}

func sha256Hex(body []byte) string {
	digest := sha256.Sum256(body)
	return fmt.Sprintf("%x", digest)
}

func hitLineNumbers(artifact rangeFixtureArtifact, overlay FixtureOverlay) []int {
	var lines []int
	for index, hit := range artifact.Lines {
		if hit == 1 {
			lines = append(lines, overlay.LineIDs[index].Line)
		}
	}
	return lines
}

func TestSwitchGeneratedTempAvoidsWholeFixtureIdentifiers(t *testing.T) {
	root := filepath.Join("testdata", "fixtures", "switch-hygiene")
	abs := mustAbsPath(t, root)
	fs, err := (NativeRootedFixtureFSOpener{}).OpenRoot(abs, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	inputs, err := ReadFixtureInputs(fs)
	if err != nil {
		_ = fs.Close()
		t.Fatal(err)
	}
	overlay, err := BuildFixtureOverlay(fixtureDataRootForTest(), abs, fs, fixtureModulePath+"/switch-hygiene", DigestFixtureInputs(inputs))
	closeErr := fs.Close()
	if err != nil {
		t.Fatal(err)
	}
	if closeErr != nil {
		t.Fatal(closeErr)
	}
	rewritten := overlay.Overlay[filepath.Join(abs, "fixture.go")]
	if !strings.Contains(rewritten, "switch _covSwitchTag2 := tag;") || strings.Contains(rewritten, "switch _covSwitchTag0 :=") || strings.Contains(rewritten, "switch _covSwitchTag1 :=") {
		t.Fatalf("generated switch temporary was not fresh across source/test/helper identifiers: %s", rewritten)
	}
}

func TestSwitchValidGoUnsupportedFixturesCompileThenFailClosed(t *testing.T) {
	fixtures := []struct {
		name    string
		message string
	}{
		{name: "switch-reject-init", message: "without an initializer"},
		{name: "switch-reject-fallthrough", message: "outside the finite phase-2A supported subset"},
		{name: "switch-reject-string-tag", message: "named integer type"},
		{name: "switch-reject-type-switch", message: "outside the finite phase-2A supported subset"},
		{name: "switch-reject-select", message: "outside the finite phase-2A supported subset"},
		{name: "switch-reject-goto-label", message: "outside the finite phase-2A supported subset"},
		{name: "switch-reject-labeled-break", message: "outside the finite phase-2A supported subset"},
	}
	for _, fixture := range fixtures {
		t.Run(fixture.name, func(t *testing.T) {
			root, err := filepath.Abs(filepath.Join("testdata", "fixtures", fixture.name))
			if err != nil {
				t.Fatal(err)
			}
			work := scratchTempDir(t, "switch-negative-"+fixture.name+"-")
			goBin := testGoBinary(t)
			binary := filepath.Join(work, "fixture.test")
			compile := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
				Path: goBin, Args: []string{"test", "-c", "-o", binary}, Dir: root,
				Env: testChildEnvironment(t, "linux", "amd64", work), Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
			})
			if !compile.Started || compile.ExitCode != 0 || compile.StartErr != nil || compile.WaitErr != nil || compile.CleanupErr != nil {
				t.Fatalf("negative fixture %s is not valid Go: %#v\n%s", fixture.name, compile, compile.Stderr)
			}
			rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
			if err != nil {
				t.Fatal(err)
			}
			inputs, err := ReadFixtureInputs(rootFS)
			if err != nil {
				_ = rootFS.Close()
				t.Fatal(err)
			}
			digest := DigestFixtureInputs(inputs)
			_, overlayErr := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/"+fixture.name, digest)
			closeErr := rootFS.Close()
			if overlayErr == nil || !strings.Contains(overlayErr.Error(), fixture.message) {
				t.Fatalf("valid-Go unsupported switch was not refused for %q: %v", fixture.message, overlayErr)
			}
			if closeErr != nil {
				t.Fatal(closeErr)
			}
		})
	}
}

func TestSwitchRawIDSchemaRejectsAliases(t *testing.T) {
	for _, tc := range []struct{ kind, edge string }{
		{"switch-eq", "true-dispatch"},
		{"switch-equality", "true"},
		{"switch-equality", "false"},
		{"switch-equality", "false-normal-exhaustion"},
		{"if", "true-dispatch"},
		{"range-guard", "true-dispatch"},
	} {
		if supportedRawBranchID(tc.kind, tc.edge) {
			t.Fatalf("raw branch alias was accepted: %s/%s", tc.kind, tc.edge)
		}
	}
	if !supportedRawBranchID("switch-equality", "true-dispatch") || !supportedRawBranchID("switch-equality", "false-next-comparison-or-no-match") {
		t.Fatal("exact current switch raw edge spelling was rejected")
	}
}

func TestSwitchAdmissionRejectsInitializerAndUnsupportedTag(t *testing.T) {
	for _, tc := range []struct{ name, want string }{
		{"switch-reject-init", "without an initializer"},
		{"switch-reject-string-tag", "named integer type"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := mustAbsPath(t, filepath.Join("testdata", "fixtures", tc.name))
			fs, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
			if err != nil {
				t.Fatal(err)
			}
			inputs, err := ReadFixtureInputs(fs)
			closeErr := fs.Close()
			if err != nil || closeErr != nil {
				t.Fatalf("read fixture: read=%v close=%v", err, closeErr)
			}
			source := inputs["fixture.go"]
			fset := token.NewFileSet()
			file, err := parser.ParseFile(fset, "fixture.go", source, parser.AllErrors)
			if err != nil {
				t.Fatal(err)
			}
			info := &types.Info{Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object), Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object), Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance)}
			config := types.Config{}
			if _, err := config.Check(fixtureModulePath+"/"+tc.name, fset, []*ast.File{file}, info); err != nil {
				t.Fatalf("valid-Go fixture did not type-check: %v", err)
			}
			inv := AnalyzeParsedSource("fixture.go", source, fset, file, info)
			err = rejectUnsupportedFixture(file, fset, inv.Branches, info)
			if err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("switch admission did not reject for %q: %v", tc.want, err)
			}
		})
	}
}

func TestSwitchInstrumentRejectsUnemittedRawIDs(t *testing.T) {
	source := sourceForTest(filepath.Join("testdata", "fixtures", "switch-c"), t)
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "fixture.go", source, parser.AllErrors)
	if err != nil {
		t.Fatal(err)
	}
	info := &types.Info{Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object), Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object), Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance)}
	config := types.Config{}
	if _, err := config.Check(fixtureModulePath+"/switch-c", fset, []*ast.File{file}, info); err != nil {
		t.Fatal(err)
	}
	inv := AnalyzeParsedSource("fixture.go", source, fset, file, info)
	inv.Branches = append(inv.Branches,
		BranchID{File: "fixture.go", Line: 1, Start: 1, Kind: "switch-equality", Edge: "true-dispatch"},
		BranchID{File: "fixture.go", Line: 1, Start: 1, Kind: "switch-equality", Edge: "false-next-comparison-or-no-match"},
	)
	_, err = instrumentFixtureSource(source, fset, file, inv, info)
	if err == nil || !strings.Contains(err.Error(), "has no emitted probe") {
		t.Fatalf("unemitted switch IDs were not refused by the completion guard: %v", err)
	}
}

func TestSwitchRewritePreservesClauseBodiesAndConditionalBreak(t *testing.T) {
	root := filepath.Join("testdata", "fixtures", "switch-s")
	fs, err := (NativeRootedFixtureFSOpener{}).OpenRoot(mustAbsPath(t, root), fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	inputs, err := ReadFixtureInputs(fs)
	closeErr := fs.Close()
	if err != nil || closeErr != nil {
		t.Fatalf("read switch source: read=%v close=%v", err, closeErr)
	}
	fs, err = (NativeRootedFixtureFSOpener{}).OpenRoot(mustAbsPath(t, root), fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	overlay, err := BuildFixtureOverlay(fixtureDataRootForTest(), mustAbsPath(t, root), fs, fixtureModulePath+"/switch-s", DigestFixtureInputs(inputs))
	closeErr = fs.Close()
	if err != nil {
		t.Fatal(err)
	}
	if closeErr != nil {
		t.Fatal(closeErr)
	}
	rewritten := overlay.Overlay[filepath.Join(mustAbsPath(t, root), "fixture.go")]
	if strings.Count(rewritten, "local := Stage(10)") != 1 || strings.Count(rewritten, "local := Stage(30)") != 1 {
		t.Fatalf("same-named clause locals were lost or duplicated:\n%s", rewritten)
	}
	if !strings.Contains(rewritten, "if covDecision(5,4,(stop)) {\n            covLine(5);break\n        }") || strings.Count(rewritten, "break") != 1 {
		t.Fatalf("conditional unlabelled break/body scope was changed:\n%s", rewritten)
	}
}

func mustAbsPath(t *testing.T, path string) string {
	t.Helper()
	absolute, err := filepath.Abs(path)
	if err != nil {
		t.Fatal(err)
	}
	return absolute
}

func TestContinuedCallAdmissionRejectsBuiltinRecover(t *testing.T) {
	source := "package fixture\n\nfunc Catch(out *any) {\n    *out = (\n        recover())\n}\n"
	fset, file, info, inv := checkedContinuedAdmissionSource(t, source)
	call := continuedAdmissionCallAtLine(t, file, fset, 5, "recover")
	identifier, ok := call.Fun.(*ast.Ident)
	if !ok {
		t.Fatal("recover call target is not an identifier")
	}
	if _, ok := info.Uses[identifier].(*types.Builtin); !ok {
		t.Fatalf("recover target object = %T, want *types.Builtin", info.Uses[identifier])
	}
	if !types.Identical(types.Unalias(info.TypeOf(call)), types.Unalias(types.Universe.Lookup("any").Type())) {
		t.Fatalf("recover result type = %v, want any", info.TypeOf(call))
	}
	assertContinuedAdmissionRefusal(t, source, fset, file, info, inv, call, "built-in recover call is unsupported")
}

func TestContinuedCallAdmissionRejectsNestedRecoverInOuterCall(t *testing.T) {
	source := "package fixture\n\nfunc passthrough(value any) any { return value }\n\nfunc Catch(out *any) {\n    *out = (\n        passthrough(recover()))\n}\n"
	fset, file, info, inv := checkedContinuedAdmissionSource(t, source)
	outer := continuedAdmissionCallAtLine(t, file, fset, 7, "passthrough")
	outerID := outer.Fun.(*ast.Ident)
	if _, ok := info.Uses[outerID].(*types.Func); !ok {
		t.Fatalf("outer call target object = %T, want *types.Func", info.Uses[outerID])
	}
	foundRecover := false
	ast.Inspect(outer, func(node ast.Node) bool {
		identifier, ok := node.(*ast.Ident)
		if !ok || identifier.Name != "recover" {
			return true
		}
		_, foundRecover = info.Uses[identifier].(*types.Builtin)
		return false
	})
	if !foundRecover {
		t.Fatal("nested recover was not resolved to the predeclared builtin object")
	}
	assertContinuedAdmissionRefusal(t, source, fset, file, info, inv, outer, "built-in recover call is unsupported")
}

func TestContinuedCallAdmissionRejectsInferredGenericCall(t *testing.T) {
	source := "package fixture\n\nfunc identity[T any](value T) T { return value }\n\nfunc Use(input int) int {\n    result := (\n        identity(input))\n    return result\n}\n"
	fset, file, info, inv := checkedContinuedAdmissionSource(t, source)
	call := continuedAdmissionCallAtLine(t, file, fset, 7, "identity")
	identifier := call.Fun.(*ast.Ident)
	instance, ok := info.Instances[identifier]
	if !ok || instance.TypeArgs == nil || instance.TypeArgs.Len() != 1 || !types.Identical(types.Unalias(instance.TypeArgs.At(0)), types.Typ[types.Int]) {
		t.Fatalf("generic call instance = %#v, want one inferred int type argument", instance)
	}
	assertContinuedAdmissionRefusal(t, source, fset, file, info, inv, call, "generic call context is unsupported")
}

func TestContinuedLiteralAdmissionRejectsGenericParent(t *testing.T) {
	source := "package fixture\n\nfunc identity[T ~int](value T) T { return value }\n\nfunc Use() int {\n    result := (\n        identity(\n            7))\n    return result\n}\n"
	fset, file, info, inv := checkedContinuedAdmissionSource(t, source)
	literal := continuedAdmissionLiteralAtLine(t, file, fset, 8)
	typeAndValue, ok := info.Types[literal]
	if !ok || !types.Identical(types.Unalias(typeAndValue.Type), types.Typ[types.Int]) {
		t.Fatalf("generic argument literal type = %v, want checked int", typeAndValue.Type)
	}
	parentCall, ok := parentMap(file)[literal].(*ast.CallExpr)
	if !ok {
		t.Fatal("generic argument literal does not have a direct call parent")
	}
	identifier := parentCall.Fun.(*ast.Ident)
	instance, ok := info.Instances[identifier]
	if !ok || instance.TypeArgs == nil || instance.TypeArgs.Len() != 1 || !types.Identical(types.Unalias(instance.TypeArgs.At(0)), types.Typ[types.Int]) {
		t.Fatalf("generic parent instance = %#v, want one inferred int type argument", instance)
	}
	assertContinuedAdmissionRefusal(t, source, fset, file, info, inv, literal, "generic call context is unsupported")
}

func TestContinuedCallAdmissionAllowsDefinedRecoverFunction(t *testing.T) {
	source := "package fixture\n\nfunc recover() int { return 1 }\n\nfunc Use() int {\n    result := (\n        recover())\n    return result\n}\n"
	fset, file, info, inv := checkedContinuedAdmissionSource(t, source)
	call := continuedAdmissionCallAtLine(t, file, fset, 7, "recover")
	identifier := call.Fun.(*ast.Ident)
	if _, ok := info.Uses[identifier].(*types.Func); !ok {
		t.Fatalf("defined recover target object = %T, want *types.Func", info.Uses[identifier])
	}
	if _, ok := info.Uses[identifier].(*types.Builtin); ok {
		t.Fatal("defined recover function resolved to the predeclared builtin")
	}
	got, err := continuedExpressionResultType(call, parentMap(file), info)
	if err != nil || !types.Identical(types.Unalias(got), types.Typ[types.Int]) {
		t.Fatalf("defined recover admission = (%v, %v), want int and nil error", got, err)
	}
	rewritten, err := instrumentFixtureSourceWithPool([]byte(source), fset, file, inv, info, map[string]bool{})
	if err != nil || !strings.Contains(rewritten, "covLine(") {
		t.Fatalf("defined recover was not admitted by the production planner: rewritten=%q err=%v", rewritten, err)
	}
}

func checkedContinuedAdmissionSource(t *testing.T, source string) (*token.FileSet, *ast.File, *types.Info, FileInventory) {
	t.Helper()
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "fixture.go", source, parser.ParseComments|parser.AllErrors)
	if err != nil {
		t.Fatalf("parse valid continued-admission source: %v", err)
	}
	info := &types.Info{
		Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object),
		Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object),
		Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance),
	}
	config := types.Config{Sizes: types.SizesFor("gc", "amd64")}
	if _, err := config.Check("fixture.local/continued-admission", fset, []*ast.File{file}, info); err != nil {
		t.Fatalf("typecheck valid continued-admission source: %v", err)
	}
	inv := AnalyzeParsedSource("fixture.go", []byte(source), fset, file, info)
	if inv.ParseError != "" || !inv.TypeAware || len(inv.UnmappedNodes) != 0 {
		t.Fatalf("continued-admission source inventory is incomplete: %#v", inv)
	}
	return fset, file, info, inv
}

func continuedAdmissionCallAtLine(t *testing.T, file *ast.File, fset *token.FileSet, line int, name string) *ast.CallExpr {
	t.Helper()
	var found *ast.CallExpr
	ast.Inspect(file, func(node ast.Node) bool {
		call, ok := node.(*ast.CallExpr)
		if !ok || fset.Position(call.Pos()).Line != line {
			return true
		}
		identifier, ok := unparenthesizeCallTarget(call.Fun).(*ast.Ident)
		if ok && identifier.Name == name {
			if found != nil {
				t.Fatalf("multiple %q calls on physical line %d", name, line)
			}
			found = call
		}
		return true
	})
	if found == nil {
		t.Fatalf("no %q call found on physical line %d", name, line)
	}
	return found
}

func continuedAdmissionLiteralAtLine(t *testing.T, file *ast.File, fset *token.FileSet, line int) *ast.BasicLit {
	t.Helper()
	var found *ast.BasicLit
	ast.Inspect(file, func(node ast.Node) bool {
		literal, ok := node.(*ast.BasicLit)
		if ok && fset.Position(literal.Pos()).Line == line {
			if found != nil {
				t.Fatalf("multiple basic literals on physical line %d", line)
			}
			found = literal
		}
		return true
	})
	if found == nil {
		t.Fatalf("no basic literal found on physical line %d", line)
	}
	return found
}

func assertContinuedAdmissionRefusal(t *testing.T, source string, fset *token.FileSet, file *ast.File, info *types.Info, inv FileInventory, candidate ast.Expr, diagnostic string) {
	t.Helper()
	if _, err := continuedExpressionResultType(candidate, parentMap(file), info); err == nil || !strings.Contains(err.Error(), diagnostic) {
		t.Fatalf("continued-expression helper refusal = %v, want diagnostic containing %q", err, diagnostic)
	}
	rewritten, err := instrumentFixtureSourceWithPool([]byte(source), fset, file, inv, info, map[string]bool{})
	if err == nil || !strings.Contains(err.Error(), diagnostic) || rewritten != "" {
		t.Fatalf("planner refusal = rewritten %q, err %v; want empty source and diagnostic containing %q", rewritten, err, diagnostic)
	}
}

func TestRangeInstrumentRejectsUnemittedBranchIDs(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", "range-byte"))
	if err != nil {
		t.Fatal(err)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	inputs, err := ReadFixtureInputs(rootFS)
	closeErr := rootFS.Close()
	if err != nil {
		t.Fatal(err)
	}
	if closeErr != nil {
		t.Fatal(closeErr)
	}
	source := inputs["fixture.go"]
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "fixture.go", source, parser.AllErrors)
	if err != nil {
		t.Fatal(err)
	}
	inv := AnalyzeParsedSource("fixture.go", source, fset, file, nil)
	inv.Branches = append(inv.Branches,
		BranchID{File: "fixture.go", Line: 1, Start: 1, Kind: "range-guard", Edge: "false-exhausted"},
		BranchID{File: "fixture.go", Line: 1, Start: 1, Kind: "range-guard", Edge: "true-body"},
	)
	_, err = instrumentFixtureSource(source, fset, file, inv)
	if err == nil || !strings.Contains(err.Error(), "has no emitted probe") {
		t.Fatalf("unemitted range branch IDs were not refused: %v", err)
	}
}

func TestInstrumentRejectsRawBranchAliasesAndCrossKindEdges(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", "range-byte"))
	if err != nil {
		t.Fatal(err)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	inputs, err := ReadFixtureInputs(rootFS)
	closeErr := rootFS.Close()
	if err != nil {
		t.Fatal(err)
	}
	if closeErr != nil {
		t.Fatal(closeErr)
	}
	source := inputs["fixture.go"]
	for _, tc := range []struct {
		name   string
		mutate func(*BranchID)
	}{
		{name: "prose-alias", mutate: func(id *BranchID) { id.Edge = "false-normal-exhaustion" }},
		{name: "phase-s-alias", mutate: func(id *BranchID) { id.Edge = "true-dispatch" }},
		{name: "cross-kind", mutate: func(id *BranchID) { id.Kind = "if" }},
		{name: "cross-kind-edge-alias", mutate: func(id *BranchID) { id.Edge = "true" }},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fset := token.NewFileSet()
			file, err := parser.ParseFile(fset, "fixture.go", source, parser.AllErrors)
			if err != nil {
				t.Fatal(err)
			}
			inv := AnalyzeParsedSource("fixture.go", source, fset, file, nil)
			changed := false
			for i := range inv.Branches {
				if inv.Branches[i].Kind == "range-guard" && inv.Branches[i].Edge == "true-body" {
					tc.mutate(&inv.Branches[i])
					changed = true
					break
				}
			}
			if !changed {
				t.Fatal("fixture did not contain its handwritten range branch ID")
			}
			_, err = instrumentFixtureSource(source, fset, file, inv)
			if err == nil || !strings.Contains(err.Error(), "unsupported raw branch ID") {
				t.Fatalf("unsupported raw ID was accepted: %v", err)
			}
		})
	}
}

func TestFixtureOverlayCompiledBinaryUsesBoundArtifactRun(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", "basic"))
	if err != nil {
		t.Fatal(err)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	defer rootFS.Close()
	inputs, err := ReadFixtureInputs(rootFS)
	if err != nil {
		t.Fatal(err)
	}
	sourceSHA := DigestFixtureInputs(inputs)
	overlay, err := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/basic", sourceSHA)
	if err != nil {
		t.Fatal(err)
	}
	work := scratchTempDir(t, "fixture-run-")
	replacements := make(map[string]string, len(overlay.Overlay))
	for target, body := range overlay.Overlay {
		path := filepath.Join(work, filepath.Base(target)+".generated.go")
		if err := os.WriteFile(path, []byte(body), 0o600); err != nil {
			t.Fatal(err)
		}
		replacements[target] = path
	}
	encoded, err := json.Marshal(struct {
		Replace map[string]string `json:"Replace"`
	}{Replace: replacements})
	if err != nil {
		t.Fatal(err)
	}
	overlayPath := filepath.Join(work, "overlay.json")
	if err := os.WriteFile(overlayPath, encoded, 0o600); err != nil {
		t.Fatal(err)
	}
	binary := filepath.Join(work, "fixture.test")
	goBin := testGoBinary(t)
	env := testChildEnvironment(t, "linux", "amd64", work)
	compile := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
		Path: goBin, Args: []string{"test", "-c", "-overlay", overlayPath, "-o", binary}, Dir: root, Env: env, Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	})
	if !compile.Started || compile.ExitCode != 0 || compile.StartErr != nil || compile.WaitErr != nil || compile.CleanupErr != nil {
		t.Fatalf("compile fixture binary: %#v\n%s", compile, compile.Stderr)
	}
	info, err := os.Stat(binary)
	if err != nil || !info.Mode().IsRegular() || info.Size() == 0 {
		t.Fatalf("compiled test binary unavailable: info=%v err=%v", info, err)
	}
	binaryIdentity, err := InspectExecutable(binary)
	if err != nil {
		t.Fatal(err)
	}
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(work)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	run, err := parentRoot.CreateRun("fixture-run-1")
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	binaryBytes, err := os.ReadFile(binary)
	if err != nil {
		t.Fatal(err)
	}
	if len(binaryBytes) == 0 {
		t.Fatal("compiled binary empty")
	}
	badBinary := filepath.Join(work, "altered.test")
	altered := append([]byte(nil), binaryBytes...)
	altered[len(altered)-1] ^= 1
	if err := os.WriteFile(badBinary, altered, 0o700); err != nil {
		t.Fatal(err)
	}
	badIdentity := ExecutableIdentity{Path: badBinary, SHA256: binaryIdentity.SHA256, Size: binaryIdentity.Size}
	badBinding, err := NewRunArtifactBinding(run, "fixture-run-1", sourceSHA, "linux/amd64", "go1.26.1", badIdentity)
	if err != nil {
		t.Fatal(err)
	}
	badResult := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{Path: badBinary, Dir: root, Env: env, Timeout: time.Second, OutputLimit: 1024, Artifact: badBinding})
	if badResult.Started || badResult.StartErr == nil || badResult.CleanupErr != nil {
		t.Fatalf("stale/mutated binary accepted: %#v", badResult)
	}
	binding, err := NewRunArtifactBinding(run, "fixture-run-1", sourceSHA, "linux/amd64", "go1.26.1", binaryIdentity)
	if err != nil {
		t.Fatal(err)
	}
	result := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{Path: binary, Dir: root, Env: env, Timeout: 30 * time.Second, OutputLimit: 4 << 20, Artifact: binding})
	if !result.Started || result.StartErr != nil || result.WaitErr != nil {
		t.Fatalf("fixture child command: %#v", result)
	}
	childStatus, err := ValidateChildArtifactStatus(result, binding)
	if err != nil {
		t.Fatalf("child status: %v; exit=%d stdout=%s stderr=%s result=%#v", err, result.ExitCode, result.Stdout, result.Stderr, result)
	}
	if result.ExitCode != 0 || childStatus.ReportedMRunStatus == nil || *childStatus.ReportedMRunStatus != 0 || childStatus.SnapshotPrimaryError != "" || childStatus.SnapshotCloseError != "" || childStatus.ChildDirectoryCloseError != "" {
		t.Fatalf("child status/exit mismatch: %#v exit=%d stdout=%s stderr=%s result=%#v", childStatus, result.ExitCode, result.Stdout, result.Stderr, result)
	}
	read := ReadSnapshot(run.Reader(), "snapshot.json", 1<<20)
	if read.Err != nil {
		t.Fatal(read.Err)
	}
	var artifact struct {
		RunID        string          `json:"run_id"`
		SourceSHA    string          `json:"source_sha256"`
		BuildContext string          `json:"build_context"`
		Toolchain    string          `json:"toolchain"`
		LineIDs      json.RawMessage `json:"line_ids"`
		BranchIDs    json.RawMessage `json:"branch_ids"`
		Lines        []uint32        `json:"lines"`
		Branches     []uint32        `json:"branches"`
		TestStatus   int             `json:"test_exit_status"`
	}
	if err := json.Unmarshal(read.Bytes, &artifact); err != nil {
		t.Fatal(err)
	}
	wantLines, _ := json.Marshal(overlay.LineIDs)
	wantBranches, _ := json.Marshal(overlay.BranchIDs)
	if artifact.RunID != "fixture-run-1" || artifact.SourceSHA != sourceSHA || artifact.BuildContext != "linux/amd64" || artifact.Toolchain != "go1.26.1" || artifact.TestStatus != 0 || !bytes.Equal(artifact.LineIDs, wantLines) || !bytes.Equal(artifact.BranchIDs, wantBranches) {
		t.Fatalf("artifact provenance mismatch: %#v", artifact)
	}
	for i, hit := range artifact.Lines {
		if hit != 1 {
			t.Errorf("line hit %d=%d", i, hit)
		}
	}
	for i, hit := range artifact.Branches {
		if hit != 1 {
			t.Errorf("branch hit %d=%d", i, hit)
		}
	}

	failedRun, err := parentRoot.CreateRun("fixture-test-failure")
	if err != nil {
		t.Fatal(err)
	}
	defer failedRun.Close()
	failedBinding, err := NewRunArtifactBinding(failedRun, "fixture-test-failure", sourceSHA, "linux/amd64", "go1.26.1", binaryIdentity)
	if err != nil {
		t.Fatal(err)
	}
	failedEnv := withEnv(env, map[string]string{"COVERAGE_TEST_STATUS_FAILURE": "1"})
	failedResult := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
		Path: binary, Args: []string{"-test.run=^TestStatusFailure$"}, Dir: root, Env: failedEnv,
		Timeout: 30 * time.Second, OutputLimit: 4 << 20, Artifact: failedBinding,
	})
	failedStatus, failedValidationErr := ValidateChildArtifactStatus(failedResult, failedBinding)
	if failedValidationErr == nil || failedResult.ExitCode == 0 || failedStatus.ReportedMRunStatus == nil || *failedStatus.ReportedMRunStatus == 0 {
		t.Fatalf("actual nonzero child status/host exit pair was lost: status=%#v validation=%v result=%#v", failedStatus, failedValidationErr, failedResult)
	}
	if failedResult.ArtifactStatusErr != nil {
		t.Fatalf("child failure status was not received independently: %#v", failedResult)
	}
	if read := ReadSnapshot(failedRun.Reader(), "snapshot.json", 1<<20); read.Err == nil {
		t.Fatal("nonzero child test status registered a readable artifact")
	}

	// A read-only pipe is still a FIFO, but it cannot carry the child status
	// record back to the parent. The generated TestMain must reject it before
	// invoking TestRun or creating a snapshot.
	readEndRun, err := parentRoot.CreateRun("fixture-read-end")
	if err != nil {
		t.Fatal(err)
	}
	defer readEndRun.Close()
	if err := readEndRun.(artifactTransferSource).prepareChildSnapshot(); err != nil {
		t.Fatal(err)
	}
	dirFD, device, inode, err := readEndRun.(artifactTransferSource).duplicateDirectoryFD()
	if err != nil {
		t.Fatal(err)
	}
	dirCopy := os.NewFile(dirFD, "read-end-run-directory")
	if dirCopy == nil {
		t.Fatal("directory descriptor was not wrapped")
	}
	statusRead, statusWrite, err := os.Pipe()
	if err != nil {
		_ = dirCopy.Close()
		t.Fatal(err)
	}
	if err := statusWrite.Close(); err != nil {
		_ = statusRead.Close()
		_ = dirCopy.Close()
		t.Fatal(err)
	}
	readEndEnv := withEnv(testChildEnvironment(t, "linux", "amd64", work), map[string]string{
		"COVERAGE_RUN_ID": "fixture-read-end", "COVERAGE_SOURCE_SHA256": sourceSHA,
		"COVERAGE_BUILD_CONTEXT": "linux/amd64", "COVERAGE_TOOLCHAIN": "go1.26.1",
		"COVERAGE_RUN_DEVICE": strconv.FormatUint(device, 10), "COVERAGE_RUN_INODE": strconv.FormatUint(inode, 10),
	})
	readEndCmd := exec.Command(binary, "-test.run=^TestRun$", "-test.v")
	readEndCmd.Dir = root
	readEndCmd.Env = readEndEnv
	readEndCmd.ExtraFiles = []*os.File{dirCopy, statusRead}
	readEndCmd.WaitDelay = 2 * time.Second
	var readEndOutput bytes.Buffer
	readEndCmd.Stdout, readEndCmd.Stderr = &readEndOutput, &readEndOutput
	if err := readEndCmd.Start(); err != nil {
		_ = dirCopy.Close()
		_ = statusRead.Close()
		t.Fatalf("start generated child with read-end status pipe: %v", err)
	}
	if err := dirCopy.Close(); err != nil {
		t.Fatal(err)
	}
	if err := statusRead.Close(); err != nil {
		t.Fatal(err)
	}
	readEndWaitErr := readEndCmd.Wait()
	var readEndExit *exec.ExitError
	if !errors.As(readEndWaitErr, &readEndExit) || readEndExit.ExitCode() == 0 {
		t.Fatalf("read-end status pipe did not fail closed: wait=%v output=%q", readEndWaitErr, readEndOutput.String())
	}
	if strings.Contains(readEndOutput.String(), "=== RUN   TestRun") {
		t.Fatalf("read-end status pipe allowed TestRun: %q", readEndOutput.String())
	}
	ownedReadEndRun := readEndRun.(*nativeArtifactRun)
	if _, err := os.Lstat(filepath.Join(ownedReadEndRun.root, "snapshot.json")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("read-end status pipe created an owned snapshot leaf: %v", err)
	}
	if read := ReadSnapshot(readEndRun.Reader(), "snapshot.json", 1<<20); read.Err == nil {
		t.Fatal("read-end status pipe created a registered child snapshot")
	}
}

func TestParentPinnedExecutablePathUsesParentDescriptorOnly(t *testing.T) {
	file, err := os.Open(testExecutable(t, "true"))
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	path, startErr, cleanupErr := parentPinnedExecutablePath(file, nativeExecutableFileOpener{})
	if startErr != nil || cleanupErr != nil {
		t.Fatalf("procfs identity check: start=%v cleanup=%v", startErr, cleanupErr)
	}
	if !strings.HasPrefix(path, "/proc/") || !strings.Contains(path, "/fd/") {
		t.Fatalf("pinned path is not parent-procfs based: %q", path)
	}
	opened, err := os.Open(path)
	if err != nil {
		t.Fatalf("parent-pinned procfs path cannot be reopened: %v", err)
	}
	openedInfo, statErr := opened.Stat()
	originalInfo, originalStatErr := file.Stat()
	closeErr := opened.Close()
	if statErr != nil || originalStatErr != nil || closeErr != nil || !os.SameFile(originalInfo, openedInfo) {
		t.Fatalf("procfs path did not resolve to pinned parent executable: stat=%v original=%v close=%v", statErr, originalStatErr, closeErr)
	}
	closed, err := os.Open(testExecutable(t, "true"))
	if err != nil {
		t.Fatal(err)
	}
	if err := closed.Close(); err != nil {
		t.Fatal(err)
	}
	if _, startErr, cleanupErr := parentPinnedExecutablePath(closed, nativeExecutableFileOpener{}); startErr == nil || cleanupErr != nil {
		t.Fatal("closed executable descriptor accepted")
	}
}

func TestFixtureOverlayRejectsUnprobedAssignmentBranches(t *testing.T) {
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", "reject"))
	if err != nil {
		t.Fatal(err)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	defer rootFS.Close()
	inputs, err := ReadFixtureInputs(rootFS)
	if err != nil {
		t.Fatal(err)
	}
	digest := DigestFixtureInputs(inputs)
	if _, err := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/reject", digest); err == nil || !strings.Contains(err.Error(), "no emitted probe") {
		t.Fatalf("assignment branch without a supported rewrite was not rejected: %v", err)
	}
}

func TestFixtureOverlayRejectsImportsWithoutExplicitExportCapabilities(t *testing.T) {
	prototype := scratchTempDir(t, "unsupported-import-")
	fixtureBase := filepath.Join(prototype, "testdata")
	root := filepath.Join(fixtureBase, "fixtures", "imports")
	if err := os.MkdirAll(root, 0o700); err != nil {
		t.Fatal(err)
	}
	for name, body := range map[string]string{fixtureMarker: "phase2a-fixture-v1\n", "go.mod": "module coverage.fixture.invalid/imports\n\ngo 1.26\n", "fixture.go": "package fixture\nimport \"time\"\nfunc F(t time.Time) bool { return t.IsZero() }\n", "fixture_test.go": "package fixture\n", "coverage_hook.go": "package fixture\n", "coverage_hook_test.go": "package fixture\n"} {
		if err := os.WriteFile(filepath.Join(root, name), []byte(body), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	fs, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	defer fs.Close()
	inputs, err := ReadFixtureInputs(fs)
	if err != nil {
		t.Fatal(err)
	}
	if overlay, err := buildFixtureOverlay(fixtureBase, root, fs, fixtureModulePath+"/imports", DigestFixtureInputs(inputs), nil); err == nil || !strings.Contains(err.Error(), "require explicit Go, runner, and export-data capabilities") || len(overlay.Overlay) != 0 {
		t.Fatalf("import without explicit capabilities did not fail closed: overlay=%#v err=%v", overlay, err)
	}
}

type importBufferArtifact struct {
	RunID      string     `json:"run_id"`
	SourceSHA  string     `json:"source_sha256"`
	TestStatus int        `json:"test_exit_status"`
	LineIDs    []LineID   `json:"line_ids"`
	BranchIDs  []BranchID `json:"branch_ids"`
	Lines      []uint32   `json:"lines"`
	Branches   []uint32   `json:"branches"`
}

type fixtureExportMapRunner struct {
	base   CommandRunner
	omit   string
	called int
}

type fixtureRecordingRunner struct {
	base    CommandRunner
	specs   []CommandSpec
	results []CommandResult
}

func (r *fixtureRecordingRunner) Run(ctx context.Context, spec CommandSpec) CommandResult {
	spec.Args = append([]string(nil), spec.Args...)
	spec.Env = append([]string(nil), spec.Env...)
	r.specs = append(r.specs, spec)
	result := r.base.Run(ctx, spec)
	r.results = append(r.results, result)
	return result
}

func (r *fixtureExportMapRunner) Run(ctx context.Context, spec CommandSpec) CommandResult {
	result := r.base.Run(ctx, spec)
	if len(spec.Args) == 0 || spec.Args[0] != "list" || result.ExitCode != 0 || result.StartErr != nil || r.omit == "" {
		return result
	}
	r.called++
	decoder := json.NewDecoder(bytes.NewReader(result.Stdout))
	var filtered bytes.Buffer
	encoder := json.NewEncoder(&filtered)
	for {
		var pkg map[string]any
		if err := decoder.Decode(&pkg); err == io.EOF {
			break
		} else if err != nil {
			result.ExitCode = 1
			result.Stderr = []byte(err.Error())
			return result
		}
		if pkg["ImportPath"] == r.omit {
			continue
		}
		if err := encoder.Encode(pkg); err != nil {
			result.ExitCode = 1
			result.Stderr = []byte(err.Error())
			return result
		}
	}
	result.Stdout = filtered.Bytes()
	return result
}

type importFaultReader struct {
	reader   io.ReadCloser
	closeErr error
	closes   int
}

func (r *importFaultReader) Read(p []byte) (int, error) { return r.reader.Read(p) }
func (r *importFaultReader) Close() error {
	r.closes++
	innerErr := r.reader.Close()
	return errors.Join(innerErr, r.closeErr)
}

type importFaultOpener struct {
	base      ExportDataOpener
	closeErr  error
	malformed bool
	opened    int
	readers   []*importFaultReader
}

type countingExportOpener struct{ calls int }

func (o *countingExportOpener) OpenExport(string) (io.ReadCloser, error) {
	o.calls++
	return nil, errors.New("unexpected export open")
}

func (o *importFaultOpener) OpenExport(path string) (io.ReadCloser, error) {
	o.opened++
	if o.malformed {
		reader := &importFaultReader{reader: io.NopCloser(strings.NewReader("not export data")), closeErr: o.closeErr}
		o.readers = append(o.readers, reader)
		return reader, nil
	}
	reader, err := o.base.OpenExport(path)
	if err != nil {
		return nil, err
	}
	wrapped := &importFaultReader{reader: reader}
	if o.opened == 1 {
		wrapped.closeErr = o.closeErr
	}
	o.readers = append(o.readers, wrapped)
	return wrapped, nil
}

func importBufferRoot(t *testing.T) (string, RootedFixtureFS, string) {
	t.Helper()
	root, err := filepath.Abs(filepath.Join("testdata", "fixtures", "import-buffer"))
	if err != nil {
		t.Fatal(err)
	}
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	inputs, err := ReadFixtureInputs(rootFS)
	if err != nil {
		_ = rootFS.Close()
		t.Fatal(err)
	}
	digest := DigestFixtureInputs(inputs)
	if digest != "53d9778da712fe52c8c42172fe49e95d817ee5dd1306c3b0a92e7dc06b793e7e" {
		_ = rootFS.Close()
		t.Fatalf("import-buffer module digest = %s", digest)
	}
	return root, rootFS, digest
}

func TestFixtureOverlayImportsBytesBuffer(t *testing.T) {
	root, rootFS, sourceSHA := importBufferRoot(t)
	defer rootFS.Close()
	work := scratchTempDir(t, "import-buffer-run-")
	goBin := testGoBinary(t)
	env := testChildEnvironment(t, "linux", "amd64", work)
	runner := &fixtureRecordingRunner{base: NativeCommandRunner{}}

	original := filepath.Join(work, "fixture.original.test")
	originalCompile := runner.Run(context.Background(), CommandSpec{
		Path: goBin, Args: []string{"test", "-tags", "import-scope-tag", "-c", "-o", original}, Dir: root, Env: env,
		Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	})
	if !originalCompile.Started || originalCompile.ExitCode != 0 || originalCompile.StartErr != nil || originalCompile.WaitErr != nil || originalCompile.CleanupErr != nil {
		t.Fatalf("compile original import fixture: %#v\n%s", originalCompile, originalCompile.Stderr)
	}
	for _, testName := range []string{"TestImportedBufferValue", "TestImportedBufferArgumentPanic"} {
		originalResult := runner.Run(context.Background(), CommandSpec{
			Path: original, Args: []string{"-test.run=^" + testName + "$", "-test.v"}, Dir: root, Env: env,
			Timeout: 30 * time.Second, OutputLimit: 4 << 20,
		})
		if !originalResult.Started || originalResult.ExitCode != 0 || originalResult.StartErr != nil || originalResult.WaitErr != nil || originalResult.CleanupErr != nil || !bytes.Contains(originalResult.Stdout, []byte("--- PASS: "+testName)) {
			t.Fatalf("original import fixture test %s: %#v\nstdout=%s\nstderr=%s", testName, originalResult, originalResult.Stdout, originalResult.Stderr)
		}
	}

	config := fixtureImportConfig{goBin: goBin, goos: "linux", goarch: "amd64", tags: []string{"import-scope-tag"}, env: env, runner: runner, exports: NativeExportDataOpener{}}
	overlay, err := buildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/import-buffer", sourceSHA, &config)
	if err != nil {
		t.Fatal(err)
	}
	foundTaggedList := false
	for _, spec := range runner.specs {
		if len(spec.Args) >= 4 && spec.Args[0] == "list" && spec.Args[1] == "-deps" && spec.Args[2] == "-export" {
			for i := 0; i+1 < len(spec.Args); i++ {
				if spec.Args[i] == "-tags" && spec.Args[i+1] == "import-scope-tag" {
					foundTaggedList = true
				}
			}
		}
	}
	if !foundTaggedList {
		t.Fatalf("go list did not receive the injected build tag: %#v", runner.specs)
	}
	wantIDs := []LineID{
		{File: "fixture.go", Line: 6, Role: "return"},
		{File: "fixture.go", Line: 7, Role: "call-or-conversion-provisional+package-selector-use+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 11, Role: "assign+call-or-conversion-provisional+typed-ident-runtime-use"},
		{File: "fixture.go", Line: 12, Role: "call-or-conversion-provisional+return+selector-access+typed-ident-runtime-use"},
	}
	if len(overlay.LineIDs) != len(wantIDs) {
		t.Fatalf("import fixture line IDs: %#v", overlay.LineIDs)
	}
	if len(overlay.BranchIDs) != 0 {
		t.Fatalf("import-buffer fixture unexpectedly contains branch IDs: %#v", overlay.BranchIDs)
	}
	for i, want := range wantIDs {
		if overlay.LineIDs[i] != want {
			t.Fatalf("import fixture raw ID %d = %#v, want %#v", i, overlay.LineIDs[i], want)
		}
	}
	generated := overlay.Overlay[filepath.Join(root, "fixture.go")]
	if !strings.Contains(generated, "(func() *raw.Buffer { covLine(") {
		t.Fatalf("generated wrapper does not preserve the checked alias-qualified result type:\n%s", generated)
	}

	replacements := make(map[string]string, len(overlay.Overlay))
	for target, body := range overlay.Overlay {
		generatedPath := filepath.Join(work, filepath.Base(target)+".generated.go")
		if err := os.WriteFile(generatedPath, []byte(body), 0o600); err != nil {
			t.Fatal(err)
		}
		replacements[target] = generatedPath
	}
	encoded, err := json.Marshal(struct {
		Replace map[string]string `json:"Replace"`
	}{Replace: replacements})
	if err != nil {
		t.Fatal(err)
	}
	overlayPath := filepath.Join(work, "overlay.json")
	if err := os.WriteFile(overlayPath, encoded, 0o600); err != nil {
		t.Fatal(err)
	}
	binary := filepath.Join(work, "fixture.overlay.test")
	overlayCompile := runner.Run(context.Background(), CommandSpec{
		Path: goBin, Args: []string{"test", "-tags", "import-scope-tag", "-c", "-overlay", overlayPath, "-o", binary}, Dir: root, Env: env,
		Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	})
	if !overlayCompile.Started || overlayCompile.ExitCode != 0 || overlayCompile.StartErr != nil || overlayCompile.WaitErr != nil || overlayCompile.CleanupErr != nil {
		t.Fatalf("compile import overlay: %#v\n%s", overlayCompile, overlayCompile.Stderr)
	}
	identity, err := InspectExecutable(binary)
	if err != nil {
		t.Fatal(err)
	}
	parentRoot, err := (nativeArtifactRunFactory{}).OpenParentRoot(work)
	if err != nil {
		t.Fatal(err)
	}
	defer parentRoot.Close()
	for _, runCase := range []struct {
		testName  string
		runID     string
		wantLines []int
	}{
		{testName: "TestImportedBufferValue", runID: "import-buffer-value", wantLines: []int{6, 7, 11, 12}},
		{testName: "TestImportedBufferArgumentPanic", runID: "import-buffer-panic", wantLines: []int{6, 7, 11}},
	} {
		run, err := parentRoot.CreateRun(runCase.runID)
		if err != nil {
			t.Fatal(err)
		}
		binding, err := NewRunArtifactBinding(run, runCase.runID, sourceSHA, "linux/amd64", "go1.26.1", identity)
		if err != nil {
			_ = run.Close()
			t.Fatal(err)
		}
		overlayResult := runner.Run(context.Background(), CommandSpec{
			Path: binary, Args: []string{"-test.run=^" + runCase.testName + "$", "-test.v"}, Dir: root, Env: env,
			Timeout: 30 * time.Second, OutputLimit: 4 << 20, Artifact: binding,
		})
		status, statusErr := ValidateChildArtifactStatus(overlayResult, binding)
		if statusErr != nil || !bytes.Contains(overlayResult.Stdout, []byte("--- PASS: "+runCase.testName)) {
			_ = run.Close()
			t.Fatalf("overlay import fixture run %s: status=%#v err=%v result=%#v\nstdout=%s\nstderr=%s", runCase.testName, status, statusErr, overlayResult, overlayResult.Stdout, overlayResult.Stderr)
		}
		read := ReadSnapshot(run.Reader(), "snapshot.json", 1<<20)
		closeErr := run.Close()
		if read.Err != nil || closeErr != nil {
			t.Fatalf("read/close import fixture snapshot %s: read=%v close=%v", runCase.testName, read.Err, closeErr)
		}
		var artifact importBufferArtifact
		if err := json.Unmarshal(read.Bytes, &artifact); err != nil {
			t.Fatal(err)
		}
		if artifact.RunID != runCase.runID || artifact.SourceSHA != sourceSHA || artifact.TestStatus != 0 || !reflect.DeepEqual(artifact.LineIDs, overlay.LineIDs) || !reflect.DeepEqual(artifact.BranchIDs, overlay.BranchIDs) || len(artifact.Lines) != len(overlay.LineIDs) || len(artifact.BranchIDs) != 0 || len(artifact.Branches) != 0 {
			t.Fatalf("import fixture snapshot provenance %s: %#v", runCase.testName, artifact)
		}
		gotHits := map[int]bool{}
		for i, hit := range artifact.Lines {
			if hit > 1 {
				t.Fatalf("nonboolean line hit %d=%d", i, hit)
			}
			if hit == 1 {
				gotHits[artifact.LineIDs[i].Line] = true
			}
		}
		if len(gotHits) != len(runCase.wantLines) {
			t.Fatalf("import fixture %s line hits %v, want %v", runCase.testName, gotHits, runCase.wantLines)
		}
		for _, line := range runCase.wantLines {
			if !gotHits[line] {
				t.Fatalf("import fixture %s line %d was not hit: %v", runCase.testName, line, gotHits)
			}
		}
		for _, hit := range artifact.Branches {
			if hit != 0 {
				t.Fatalf("import fixture %s unexpectedly has branch hits: %v", runCase.testName, artifact.Branches)
			}
		}
	}
}

func TestFixtureImportExportFailuresFailClosed(t *testing.T) {
	root, rootFS, sourceSHA := importBufferRoot(t)
	defer rootFS.Close()
	goBin := testGoBinary(t)
	work := scratchTempDir(t, "import-buffer-faults-")
	env := testChildEnvironment(t, "linux", "amd64", work)

	t.Run("missing export map entry", func(t *testing.T) {
		opener := &countingExportOpener{}
		mapRunner := &fixtureExportMapRunner{base: NativeCommandRunner{}, omit: "bytes"}
		config := fixtureImportConfig{goBin: goBin, goos: "linux", goarch: "amd64", env: env, runner: mapRunner, exports: opener}
		overlay, err := buildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/import-buffer", sourceSHA, &config)
		if err == nil || !strings.Contains(err.Error(), "missing export data for import bytes") || len(overlay.LineIDs) != 0 || len(overlay.BranchIDs) != 0 || len(overlay.Overlay) != 0 {
			t.Fatalf("missing bytes export did not fail closed: overlay=%#v err=%v", overlay, err)
		}
		if mapRunner.called != 1 || opener.calls != 0 {
			t.Fatalf("missing export opened data or skipped metadata: map_calls=%d open_calls=%d", mapRunner.called, opener.calls)
		}
	})

	t.Run("direct allowlist refusal", func(t *testing.T) {
		opener := &countingExportOpener{}
		tracked, err := NewCloseTrackingExportOpener(opener, 256<<20, map[string]bool{"/allowed/bytes.a": true})
		if err != nil {
			t.Fatal(err)
		}
		if _, err := tracked.OpenExport("/other/bytes.a"); err == nil || !strings.Contains(err.Error(), "not in the compiler-provided allowlist") {
			t.Fatalf("unlisted export path was accepted: %v", err)
		}
		if opener.calls != 0 {
			t.Fatalf("refused export reached source opener: calls=%d", opener.calls)
		}
	})

	t.Run("successful check retains close failure without primary", func(t *testing.T) {
		closeSentinel := errors.New("injected export close sentinel")
		opener := &importFaultOpener{base: NativeExportDataOpener{}, closeErr: closeSentinel}
		config := fixtureImportConfig{goBin: goBin, goos: "linux", goarch: "amd64", env: env, runner: NativeCommandRunner{}, exports: opener}
		overlay, err := buildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/import-buffer", sourceSHA, &config)
		if err == nil || !errors.Is(err, closeSentinel) || strings.Contains(err.Error(), "type-check fixture:") || len(overlay.LineIDs) != 0 || len(overlay.BranchIDs) != 0 || len(overlay.Overlay) != 0 {
			t.Fatalf("successful type check plus close failure was misclassified: overlay=%#v err=%v", overlay, err)
		}
		if opener.opened == 0 {
			t.Fatal("valid export bytes were not opened")
		}
		for i, reader := range opener.readers {
			if reader.closes != 1 {
				t.Fatalf("valid export reader %d close count = %d", i, reader.closes)
			}
		}
	})

	t.Run("malformed export retains typecheck and close failures", func(t *testing.T) {
		closeSentinel := errors.New("injected malformed export close sentinel")
		opener := &importFaultOpener{closeErr: closeSentinel, malformed: true}
		config := fixtureImportConfig{goBin: goBin, goos: "linux", goarch: "amd64", env: env, runner: NativeCommandRunner{}, exports: opener}
		overlay, err := buildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/import-buffer", sourceSHA, &config)
		if err == nil || !errors.Is(err, closeSentinel) || !strings.Contains(err.Error(), "type-check fixture:") || len(overlay.LineIDs) != 0 || len(overlay.BranchIDs) != 0 || len(overlay.Overlay) != 0 {
			t.Fatalf("malformed export plus close failure was misclassified: overlay=%#v err=%v", overlay, err)
		}
		if opener.opened == 0 {
			t.Fatal("malformed export reader was not opened")
		}
		for i, reader := range opener.readers {
			if reader.closes != 1 {
				t.Fatalf("malformed export reader %d close count = %d", i, reader.closes)
			}
		}
	})
}

func fixtureInputNames() []string {
	return []string{fixtureMarker, "go.mod", "fixture.go", "fixture_test.go", "coverage_hook.go", "coverage_hook_test.go"}
}

func sourceForTest(root string, t *testing.T) []byte {
	t.Helper()
	rootFS, err := (NativeRootedFixtureFSOpener{}).OpenRoot(root, fixtureInputNames())
	if err != nil {
		t.Fatal(err)
	}
	defer rootFS.Close()
	reader, err := rootFS.OpenRegular("fixture.go")
	if err != nil {
		t.Fatal(err)
	}
	data, err := ReadBoundedAndClose(reader, 4<<20)
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func findBranchEdge(ids []BranchID, start int, kind, edge string) int {
	for i, id := range ids {
		if id.Start == start && id.Kind == kind && id.Edge == edge {
			return i
		}
	}
	return -1
}

func analyzeTypedFixture(t *testing.T, source string) FileInventory {
	t.Helper()
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "sample.go", source, parser.ParseComments|parser.AllErrors)
	if err != nil {
		t.Fatal(err)
	}
	info := &types.Info{
		Types: make(map[ast.Expr]types.TypeAndValue), Defs: make(map[*ast.Ident]types.Object), Uses: make(map[*ast.Ident]types.Object),
		Selections: make(map[*ast.SelectorExpr]*types.Selection), Implicits: make(map[ast.Node]types.Object),
		Scopes: make(map[ast.Node]*types.Scope), Instances: make(map[*ast.Ident]types.Instance),
	}
	conf := types.Config{Importer: goldenImporter{}, Sizes: types.SizesFor("gc", "amd64")}
	if _, err := conf.Check("fixture.local/sample", fset, []*ast.File{file}, info); err != nil {
		t.Fatal(err)
	}
	return AnalyzeParsedSource("sample.go", []byte(source), fset, file, info)
}

type goldenImporter struct{}

func (goldenImporter) Import(path string) (*types.Package, error) {
	pkg := types.NewPackage(path, path)
	switch path {
	case "errors":
		result := types.NewVar(token.NoPos, nil, "err", types.Universe.Lookup("error").Type())
		params := types.NewTuple(types.NewVar(token.NoPos, nil, "text", types.Typ[types.String]))
		results := types.NewTuple(result)
		pkg.Scope().Insert(types.NewFunc(token.NoPos, pkg, "New", types.NewSignatureType(nil, nil, nil, params, results, false)))
	case "time":
		named := types.NewNamed(types.NewTypeName(token.NoPos, pkg, "Time", nil), types.NewStruct(nil, nil), nil)
		recv := types.NewVar(token.NoPos, nil, "t", named)
		sig := types.NewSignatureType(recv, nil, nil, types.NewTuple(), types.NewTuple(types.NewVar(token.NoPos, nil, "", types.Typ[types.Bool])), false)
		named.AddMethod(types.NewFunc(token.NoPos, pkg, "IsZero", sig))
		pkg.Scope().Insert(types.NewTypeName(token.NoPos, pkg, "Time", named))
	default:
		return nil, errors.New("golden importer rejects unpinned import " + path)
	}
	pkg.MarkComplete()
	return pkg, nil
}

func TestLineIDsIncludeRuntimeNodesAndExcludeTypeOnlyTokens(t *testing.T) {
	source := `package sample
import "errors"
const compileOnly = 2
type S struct { X int }
func sample(f func(int, int), x bool) int {
    if x {
        f(
            1,
            2,
        )
    }
    return compileOnly
}
var startup = errors.New("start")
var zero int
`
	got := analyzeTypedFixture(t, source)
	if got.ParseError != "" {
		t.Fatal(got.ParseError)
	}
	lines := map[int]bool{}
	for _, id := range got.Lines {
		lines[id.Line] = true
	}
	for _, line := range []int{6, 7, 8, 9, 12, 14, 15} {
		if !lines[line] {
			t.Fatalf("runtime line %d missing: %#v", line, got.Lines)
		}
	}
	for _, line := range []int{1, 2, 3, 4, 5, 10, 11, 13} {
		if lines[line] {
			t.Fatalf("declaration/type/import/delimiter-only line %d was marked executable: %#v", line, got.Lines)
		}
	}
}

func TestTypedLineRolesForStructMapParenSelectorAndLvalue(t *testing.T) {
	source := `package sample
type S struct { Field int }
func (s S) get() int {
    return s.
        Field
}
func use(int, int, int) {}
func f(v int, idx int, xs []int) int {
    use(
        1,
        v,
        idx,
    )
    s := S{
        Field:
            v,
    }
    m := map[int]int{
        idx:
            v,
    }
    _ = s
    _ = m
    xs[
        idx] = v
    return xs[idx]
}
func p(v int) int { return (
    v) }
`
	got := analyzeTypedFixture(t, source)
	if !got.TypeAware || got.ParseError != "" {
		t.Fatalf("not type-aware: %#v", got)
	}
	lines := map[int]LineID{}
	for _, id := range got.Lines {
		lines[id.Line] = id
	}
	for _, line := range []int{4, 5, 9, 10, 11, 12, 14, 16, 18, 19, 20, 22, 23, 24, 25, 26, 28, 29} {
		if _, ok := lines[line]; !ok {
			t.Errorf("expected executable line %d absent; ids=%#v", line, got.Lines)
		}
	}
	for _, line := range []int{1, 2, 3, 6, 7, 8, 13, 15, 17, 21, 27, 30} {
		if _, ok := lines[line]; ok {
			t.Errorf("non-runtime/declaration/struct-key/delimiter line %d present as %#v", line, lines[line])
		}
	}
	if !strings.Contains(lines[5].Role, "selector") {
		t.Fatalf("selector's own continued line lost its role: %#v", lines[5])
	}
	if !strings.Contains(lines[19].Role, "typed-ident-runtime-use") || !strings.Contains(lines[25].Role, "typed-ident-runtime-use") {
		t.Fatalf("map key or index lvalue operand lost typed runtime role: %#v %#v", lines[19], lines[25])
	}
	if !strings.Contains(lines[10].Role, "literal") || !strings.Contains(lines[11].Role, "typed-ident-runtime-use") {
		t.Fatalf("continued runtime constant/value arguments lost roles: %#v %#v", lines[10], lines[11])
	}
}

func TestTypedSelectorPositionSeparatesTypeAndRuntimeAccess(t *testing.T) {
	source := `package sample
import "time"
func typeOnly(t time.
    Time) {}
func runtime(t time.Time) bool { return t.
    IsZero() }
`
	got := analyzeTypedFixture(t, source)
	lines := map[int]LineID{}
	for _, id := range got.Lines {
		lines[id.Line] = id
	}
	if _, ok := lines[4]; ok {
		t.Fatalf("type selector continuation was marked runtime: %#v", lines[4])
	}
	if _, ok := lines[6]; !ok {
		t.Fatalf("runtime selector continuation was omitted: %#v", got.Lines)
	}
}

func TestRuntimeConstantsRemainEligibleInContinuedArguments(t *testing.T) {
	source := `package sample
const answer = 7
func take(int, bool) {}
func f(flag bool) {
    take(
        answer,
        flag &&
            true,
    )
}
`
	got := analyzeTypedFixture(t, source)
	lines := map[int]bool{}
	for _, id := range got.Lines {
		lines[id.Line] = true
	}
	for _, line := range []int{5, 6, 7, 8} {
		if !lines[line] {
			t.Errorf("runtime constant/argument line %d missing: %#v", line, got.Lines)
		}
	}
	for _, line := range []int{1, 2, 3, 4, 9, 10} {
		if lines[line] {
			t.Errorf("declaration/delimiter-only line %d marked runtime: %#v", line, got.Lines)
		}
	}
}

func TestAddressableCompositeLiteralRemainsRuntimeExpression(t *testing.T) {
	source := `package sample
type S struct { Field int }
func f(v int) *S {
    return &S{
        Field:
            v,
    }
}
`
	got := analyzeTypedFixture(t, source)
	lines := map[int]bool{}
	for _, id := range got.Lines {
		lines[id.Line] = true
	}
	for _, line := range []int{4, 6} {
		if !lines[line] {
			t.Errorf("addressable runtime expression line %d missing: %#v", line, got.Lines)
		}
	}
	if lines[1] || lines[2] || lines[3] || lines[5] || lines[7] || lines[8] {
		t.Fatalf("type/struct-key/delimiter line was treated as runtime: %#v", got.Lines)
	}
}

func edgeKeys(got []BranchID) []string {
	keys := make([]string, 0, len(got))
	for _, id := range got {
		keys = append(keys, id.Kind+":"+id.Edge)
	}
	return keys
}

func TestC1RawIDsForIfAndRange(t *testing.T) {
	ifSource := `package sample; func f(a,b bool){ if a && b {} }`
	ifStart := strings.Index(ifSource, "a && b")
	bStart := strings.Index(ifSource, "b {}")
	gotIf := AnalyzeSource("sample.go", []byte(ifSource))
	wantIf := []BranchID{
		{File: "sample.go", Line: 1, Start: ifStart, Kind: "short-circuit-&&", Edge: "false"},
		{File: "sample.go", Line: 1, Start: ifStart, Kind: "short-circuit-&&", Edge: "true"},
		{File: "sample.go", Line: 1, Start: bStart, Kind: "if", Edge: "false"},
		{File: "sample.go", Line: 1, Start: bStart, Kind: "if", Edge: "true"},
	}
	if !sameJSON(gotIf.Branches, wantIf) {
		t.Fatalf("if&& raw IDs got %#v want %#v", gotIf.Branches, wantIf)
	}

	rangeSource := `package sample; func f(xs []int){ for range xs {} }`
	rangeStart := strings.Index(rangeSource, "for range")
	gotRange := AnalyzeSource("sample.go", []byte(rangeSource))
	wantRange := []BranchID{
		{File: "sample.go", Line: 1, Start: rangeStart, Kind: "range-guard", Edge: "false-exhausted"},
		{File: "sample.go", Line: 1, Start: rangeStart, Kind: "range-guard", Edge: "true-body"},
	}
	if !sameJSON(gotRange.Branches, wantRange) {
		t.Fatalf("range raw IDs got %#v want %#v", gotRange.Branches, wantRange)
	}
}

func TestNestedFuncLiteralC1RawIDsDoNotLeakAcrossFunctionScopes(t *testing.T) {
	source := `package sample; func f(a,b bool) { if (func() bool { if a && b {}; return true })() {} }`
	outer := strings.Index(source, "(func()")
	innerAnd := strings.Index(source, "a && b")
	innerB := strings.Index(source, "b {}")
	got := AnalyzeSource("sample.go", []byte(source))
	want := []BranchID{
		{File: "sample.go", Line: 1, Start: outer, Kind: "if", Edge: "false"},
		{File: "sample.go", Line: 1, Start: outer, Kind: "if", Edge: "true"},
		{File: "sample.go", Line: 1, Start: innerAnd, Kind: "short-circuit-&&", Edge: "false"},
		{File: "sample.go", Line: 1, Start: innerAnd, Kind: "short-circuit-&&", Edge: "true"},
		{File: "sample.go", Line: 1, Start: innerB, Kind: "if", Edge: "false"},
		{File: "sample.go", Line: 1, Start: innerB, Kind: "if", Edge: "true"},
	}
	sort.Slice(want, func(i, j int) bool {
		if want[i].Start != want[j].Start {
			return want[i].Start < want[j].Start
		}
		if want[i].Kind != want[j].Kind {
			return want[i].Kind < want[j].Kind
		}
		return want[i].Edge < want[j].Edge
	})
	if !sameJSON(got.Branches, want) {
		t.Fatalf("nested FuncLit C1 IDs got %#v want %#v", got.Branches, want)
	}
}

func TestBranchIDsForIfShortCircuitAndValueContext(t *testing.T) {
	for _, tc := range []struct {
		name string
		src  string
		want []string
	}{
		{"if-and", `package sample; func f(a,b bool){ if a && b {} }`, []string{"short-circuit-&&:false", "short-circuit-&&:true", "if:false", "if:true"}},
		{"return-and", `package sample; func f(a,b bool) bool { return a && b }`, []string{"short-circuit-&&:false", "short-circuit-&&:true"}},
		{"return-or-chain", `package sample; func f(a,b,c bool) bool { return a || b || c }`, []string{"short-circuit-||:false", "short-circuit-||:true", "short-circuit-||:false", "short-circuit-||:true"}},
		{"return-nested", `package sample; func f(a,b,c bool) bool { return (a && b) || c }`, []string{"short-circuit-&&:false", "short-circuit-&&:true", "short-circuit-||:false", "short-circuit-||:true"}},
		{"return-and-or", `package sample; func f(a,b,c bool) bool { return a && (b || c) }`, []string{"short-circuit-&&:false", "short-circuit-&&:true", "short-circuit-||:false", "short-circuit-||:true"}},
		{"if-nested", `package sample; func f(a,b,c bool) { if (a && b) || c {} }`, []string{"short-circuit-&&:false", "short-circuit-&&:true", "short-circuit-||:false", "short-circuit-||:true", "if:false", "if:true"}},
		{"return-compared", `package sample; func f(a,b,c bool) bool { return (a && b) == c }`, []string{"short-circuit-&&:false", "short-circuit-&&:true"}},
		{"if-compared", `package sample; func f(a,b,c bool) { if (a && b) == c {} }`, []string{"short-circuit-&&:false", "short-circuit-&&:true", "if:false", "if:true"}},
		{"if-call-argument", `package sample; func g(bool) bool { return true }; func f(a,b bool) { if g(a && b) {} }`, []string{"if:false", "if:true", "short-circuit-&&:false", "short-circuit-&&:true"}},
		{"func-literal-if-body", `package sample; func f(a,b bool) { if (func() bool { if a && b {}; return true })() {} }`, []string{"if:false", "if:true", "short-circuit-&&:false", "short-circuit-&&:true", "if:false", "if:true"}},
		{"func-literal-return-body", `package sample; func f(a,b bool) { if (func() bool { return a && b })() {} }`, []string{"if:false", "if:true", "short-circuit-&&:false", "short-circuit-&&:true"}},
		{"if-short-circuit-break", `package sample; func f(more bool) { for { if !more { break } } }`, []string{"if:false", "if:true"}},
		{"const-no-branches", `package sample; const x = true && false; func f() bool { return x }`, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := AnalyzeSource("sample.go", []byte(tc.src))
			if got.ParseError != "" {
				t.Fatal(got.ParseError)
			}
			keys := edgeKeys(got.Branches)
			if len(keys) != len(tc.want) {
				t.Fatalf("got %v, want %v", keys, tc.want)
			}
			sort.Strings(keys)
			sort.Strings(tc.want)
			for i := range keys {
				if keys[i] != tc.want[i] {
					t.Fatalf("got %v, want %v", keys, tc.want)
				}
			}
		})
	}
}

func TestSwitchMultiExpressionAndRangeInventory(t *testing.T) {
	source := `package sample
func f(x int, values []int) {
    for range values { }
    switch x { case 1, 2:; default: }
}`
	got := AnalyzeSource("sample.go", []byte(source))
	if got.ParseError != "" {
		t.Fatal(got.ParseError)
	}
	kinds := map[string]int{}
	for _, id := range got.Branches {
		kinds[id.Kind]++
	}
	if kinds["range-guard"] != 2 || kinds["switch-equality"] != 4 {
		t.Fatalf("branch inventory=%#v ids=%#v", kinds, got.Branches)
	}
	for _, id := range got.Branches {
		if id.Kind == "range-guard" && id.Edge != "true-body" && id.Edge != "false-exhausted" {
			t.Fatalf("range break/body outcome was misclassified as exhaustion: %#v", id)
		}
	}
}

func TestTaggedSwitchThreeComparisonsAndNoDuplicateDispatch(t *testing.T) {
	source := `package sample; func f(x int) { switch x { case 1, 2, 3: } }`
	got := AnalyzeSource("sample.go", []byte(source))
	if got.ParseError != "" {
		t.Fatal(got.ParseError)
	}
	if len(got.Branches) != 6 {
		t.Fatalf("want six comparison edges, got %#v", got.Branches)
	}
	want := make([]BranchID, 0, 6)
	for _, needle := range []string{"1,", "2,", "3:"} {
		start := strings.Index(source, needle)
		if start < 0 {
			t.Fatalf("missing fixture token %q", needle)
		}
		want = append(want,
			BranchID{File: "sample.go", Line: 1, Start: start, Kind: "switch-equality", Edge: "false-next-comparison-or-no-match"},
			BranchID{File: "sample.go", Line: 1, Start: start, Kind: "switch-equality", Edge: "true-dispatch"},
		)
	}
	sort.Slice(want, func(i, j int) bool {
		return want[i].Start < want[j].Start || want[i].Start == want[j].Start && want[i].Edge < want[j].Edge
	})
	if !sameJSON(got.Branches, want) {
		t.Fatalf("tagged switch raw IDs got %#v want %#v", got.Branches, want)
	}
}

func TestUnsupportedConstructIsVisible(t *testing.T) {
	got := AnalyzeSource("sample.go", []byte(`package sample; func f(ch chan int){ select { case <-ch: } }`))
	found := false
	for _, id := range got.Branches {
		if id.Kind == "unsupported" && id.Edge == "select" {
			found = true
		}
	}
	if !found {
		t.Fatalf("select was omitted: %#v", got.Branches)
	}
}

func TestUnsupportedControlFlowIsVisible(t *testing.T) {
	fixtures := []struct{ name, source, edge string }{
		{"goto", `package sample; func f(){ goto done; done: }`, "goto"},
		{"label", `package sample; func f(){ done: return }`, "label"},
		{"range-break", `package sample; func f(xs []int){ for range xs { break } }`, "range-targeted-break"},
	}
	for _, fixture := range fixtures {
		t.Run(fixture.name, func(t *testing.T) {
			got := AnalyzeSource("sample.go", []byte(fixture.source))
			found := false
			for _, id := range got.Branches {
				if id.Kind == "unsupported" && id.Edge == fixture.edge {
					found = true
				}
			}
			if !found {
				t.Fatalf("unsupported control flow %q was hidden: %#v", fixture.edge, got.Branches)
			}
		})
	}
}

func TestRatioControlsAndInvalidCounts(t *testing.T) {
	for _, tc := range []struct {
		covered, eligible int64
		pass              bool
	}{
		{19, 20, true}, {18, 20, false}, {9499, 10000, false}, {9500, 10000, true}, {0, 0, false}, {-1, 20, false}, {21, 20, false},
		{950000000000000000, 1000000000000000000, true},
	} {
		err := ValidateRatio(tc.covered, tc.eligible)
		if (err == nil) != tc.pass {
			t.Fatalf("ValidateRatio(%d,%d): err=%v pass=%v", tc.covered, tc.eligible, err, tc.pass)
		}
	}
	if ValidateRatio(18, 20) == nil {
		t.Fatal("18/20 must fail")
	}
	// Independent line-only and branch-only controls use the same exact gate.
	if ValidateRatio(18, 20) == nil || ValidateRatio(20, 20) != nil {
		t.Fatal("line-only control failed to distinguish line metric")
	}
	if ValidateRatio(20, 20) != nil || ValidateRatio(18, 20) == nil {
		t.Fatal("branch-only control failed to distinguish branch metric")
	}
	if err := ValidateMetrics(MetricCounts{LinesCovered: 18, LinesEligible: 20, BranchesCovered: 20, BranchesEligible: 20}); err == nil {
		t.Fatal("line-only failure was hidden by passing branch metric")
	}
	if err := ValidateMetrics(MetricCounts{LinesCovered: 20, LinesEligible: 20, BranchesCovered: 18, BranchesEligible: 20}); err == nil {
		t.Fatal("branch-only failure was hidden by passing line metric")
	}
	if err := ValidateMetrics(MetricCounts{LinesCovered: 19, LinesEligible: 20, BranchesCovered: 19, BranchesEligible: 20}); err != nil {
		t.Fatalf("both 19/20 metrics should pass: %v", err)
	}
}

func TestJSONCountParserRejectsNonIntegerAndOverflow(t *testing.T) {
	for _, token := range []string{"", `"19"`, "19.0", "1e2", "9223372036854775808", "--1", "+1", "01", "null"} {
		if _, err := ParseCountJSON([]byte(token)); err == nil {
			t.Errorf("accepted invalid count token %q", token)
		}
	}
	if value, err := ParseCountJSON([]byte("19")); err != nil || value != 19 {
		t.Fatalf("ParseCountJSON(19)=(%d,%v)", value, err)
	}
}

func TestReportIDsFailClosed(t *testing.T) {
	base := []string{"f:1:stmt", "f:2:if:true"}
	cases := []struct {
		name, source string
		observed     []string
		complete     bool
		pass         bool
	}{
		{"complete", "sha", []string{"f:1:stmt", "f:2:if:true"}, true, true},
		{"missing", "sha", []string{"f:1:stmt"}, true, false},
		{"extra", "sha", []string{"f:1:stmt", "f:2:if:true", "f:3:extra"}, true, false},
		{"source", "other", []string{"f:1:stmt", "f:2:if:true"}, true, false},
		{"incomplete", "sha", []string{"f:1:stmt", "f:2:if:true"}, false, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			err := ValidateIDs(base, tc.observed, "sha", tc.source, tc.complete)
			if (err == nil) != tc.pass {
				t.Fatalf("ValidateIDs err=%v pass=%v", err, tc.pass)
			}
		})
	}
}

func TestManifestCannotClaimMeasurement(t *testing.T) {
	m := Manifest{InventoryComplete: false, InstrumentationComplete: false, LineMeasured: false, BranchMeasured: false, CoverageStatus: "unmeasured"}
	if m.InstrumentationComplete || m.LineMeasured || m.BranchMeasured || !strings.Contains(m.CoverageStatus, "unmeasured") {
		t.Fatalf("prototype report could claim coverage: %#v", m)
	}
	if m.InventoryComplete {
		t.Fatalf("unreviewed inventory claimed completeness: %#v", m)
	}
}

func TestManifestBuildsFromPinnedCleanFixture(t *testing.T) {
	root := scratchTempDir(t, "manifest-")
	write := func(name, content string) {
		t.Helper()
		path := filepath.Join(root, name)
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("go.mod", "module fixture.local/sample\n\ngo 1.26\n")
	write("sample.go", `package sample
import "errors"
var startup = errors.New("start")
func F(x bool) int { if x { return 1 }; return 0 }
`)
	env := testChildEnvironment(t, "linux", "amd64", scratchTestRoot(t))
	for _, args := range [][]string{{"init"}, {"add", "go.mod", "sample.go"}, {"-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "-m", "fixture"}} {
		result := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{Path: testGitBinary(t), Args: append([]string{"-C", root}, args...), Dir: root, Env: env, Timeout: 30 * time.Second, OutputLimit: 1 << 20})
		if !result.Started || result.ExitCode != 0 || result.StartErr != nil || result.WaitErr != nil || result.CleanupErr != nil {
			t.Fatalf("git %v: %#v", args, result)
		}
	}
	head, err := gitHead(root, testGitBinary(t), env, NativeCommandRunner{})
	if err != nil {
		t.Fatal(err)
	}
	goBin := testGoBinary(t)
	build := func(expected string) (Manifest, error) {
		return BuildManifest(root, expected, goBin, testGitBinary(t), "linux", "amd64", nil,
			NativeRootedFixtureFSOpener{}, NativeCommandRunner{}, NativeExportDataOpener{}, env)
	}
	m, err := build(head)
	if err != nil {
		t.Fatal(err)
	}
	if m.ActualHead != head || m.GoVersion == "" || !m.TypeChecked || m.InventoryComplete || m.InstrumentationComplete || m.CoverageStatus != "unmeasured" || len(m.Files) != 1 || !m.Files[0].TypeAware {
		t.Fatalf("unexpected fixture manifest: %#v", m)
	}
	if len(m.GoFiles) != 1 || m.GoFiles[0] != "sample.go" || len(m.TestGoFiles) != 0 {
		t.Fatalf("unexpected file selection: %#v", m)
	}
	if m.GoBinary != testGoBinary(t) {
		t.Fatalf("toolchain provenance not pinned: %#v", m.GoBinary)
	}
	if _, err := build(strings.Repeat("0", 40)); err == nil {
		t.Fatal("source HEAD mismatch was accepted")
	}
	if err := os.WriteFile(filepath.Join(root, "sample.go"), []byte("package sample\nfunc F() {}\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, err := build(head); err == nil {
		t.Fatal("dirty source was accepted")
	}
}

func TestManifestRejectsRelativeRootBeforeHostCalls(t *testing.T) {
	_, err := BuildManifest("relative/source", strings.Repeat("a", 40), "/absolute/go", "/absolute/git", "linux", "amd64", nil, nil, nil, nil, nil)
	if err == nil || !strings.Contains(err.Error(), "root must be absolute") {
		t.Fatalf("relative source root did not fail before host operations: %v", err)
	}
}

type packageInitializerCommandEvidence struct {
	Index                 int      `json:"index"`
	Path                  string   `json:"path"`
	Args                  []string `json:"args"`
	Dir                   string   `json:"dir"`
	Env                   []string `json:"env"`
	TimeoutNanoseconds    int64    `json:"timeout_nanoseconds"`
	OutputLimit           int64    `json:"output_limit"`
	ArtifactBinding       bool     `json:"artifact_binding_present"`
	Started               bool     `json:"started"`
	StartError            string   `json:"start_error,omitempty"`
	ExitCode              int      `json:"exit_code"`
	Signal                string   `json:"signal,omitempty"`
	TimedOut              bool     `json:"timed_out"`
	Canceled              bool     `json:"canceled"`
	WaitError             string   `json:"wait_error,omitempty"`
	CleanupError          string   `json:"cleanup_error,omitempty"`
	StdoutPath            string   `json:"stdout_path"`
	StdoutSize            int      `json:"stdout_size"`
	StdoutSHA256          string   `json:"stdout_sha256"`
	StdoutTruncated       bool     `json:"stdout_truncated"`
	StderrPath            string   `json:"stderr_path"`
	StderrSize            int      `json:"stderr_size"`
	StderrSHA256          string   `json:"stderr_sha256"`
	StderrTruncated       bool     `json:"stderr_truncated"`
	ArtifactStatusPresent bool     `json:"artifact_status_present"`
	ArtifactStatusError   string   `json:"artifact_status_error,omitempty"`
}

type packageInitializerFailureDiagnostics struct {
	Version                    int                                 `json:"version"`
	Fixture                    string                              `json:"fixture"`
	FixtureRoot                string                              `json:"fixture_root"`
	WorkRoot                   string                              `json:"work_root"`
	FailedRunRoot              string                              `json:"failed_run_root"`
	RunID                      string                              `json:"run_id"`
	SourceSHA256               string                              `json:"source_sha256"`
	OriginalBinaryPath         string                              `json:"original_binary_path"`
	OriginalBinarySize         int64                               `json:"original_binary_size"`
	OriginalBinarySHA256       string                              `json:"original_binary_sha256"`
	OverlayBinaryPath          string                              `json:"overlay_binary_path"`
	OverlayBinarySize          int64                               `json:"overlay_binary_size"`
	OverlayBinarySHA256        string                              `json:"overlay_binary_sha256"`
	OverlayExecutableIdentity  ExecutableIdentity                  `json:"overlay_executable_identity"`
	RunBuildContext            string                              `json:"run_build_context"`
	RunToolchain               string                              `json:"run_toolchain"`
	Commands                   []packageInitializerCommandEvidence `json:"commands"`
	StatusValidationError      string                              `json:"status_validation_error"`
	SnapshotReadError          string                              `json:"snapshot_read_error"`
	RunCloseError              string                              `json:"run_close_error,omitempty"`
	SnapshotPathExpectedAbsent string                              `json:"snapshot_path_expected_absent"`
}

func errorText(err error) string {
	if err == nil {
		return ""
	}
	return err.Error()
}

func fileSizeAndSHA256(path string) (int64, string, error) {
	info, err := os.Lstat(path)
	if err != nil {
		return 0, "", err
	}
	if !info.Mode().IsRegular() {
		return 0, "", fmt.Errorf("expected regular file at %q, got mode %s", path, info.Mode())
	}
	data, err := os.ReadFile(path)
	if err != nil {
		return 0, "", err
	}
	digest := sha256.Sum256(data)
	return int64(len(data)), fmt.Sprintf("%x", digest), nil
}

func writePackageInitializerFailureDiagnostics(
	diagnosticPath string,
	workRoot string,
	candidate *rangeFixtureCandidate,
	specs []CommandSpec,
	results []CommandResult,
	statusErr error,
	snapshotErr error,
	runCloseErr error,
) error {
	if len(specs) != len(results) || len(specs) < 4 {
		return fmt.Errorf("package initializer diagnostic command/result count mismatch: specs=%d results=%d", len(specs), len(results))
	}
	if filepath.Dir(diagnosticPath) != workRoot || filepath.Dir(filepath.Join(workRoot, "package-init-panic-run-981")) != workRoot {
		return errors.New("package initializer diagnostics must be outside the failed run leaf and inside its owned work root")
	}
	originalSize, originalSHA, err := fileSizeAndSHA256(candidate.original)
	if err != nil {
		return fmt.Errorf("read original test binary identity: %w", err)
	}
	overlaySize, overlaySHA, err := fileSizeAndSHA256(candidate.binary)
	if err != nil {
		return fmt.Errorf("read overlay test binary identity: %w", err)
	}
	diagnostics := packageInitializerFailureDiagnostics{
		Version: 1, Fixture: "package-init-panic", FixtureRoot: candidate.root, WorkRoot: workRoot,
		FailedRunRoot: filepath.Join(workRoot, "package-init-panic-run-981"), RunID: "package-init-panic-run-981",
		SourceSHA256: candidate.sourceSHA, OriginalBinaryPath: candidate.original, OriginalBinarySize: originalSize,
		OriginalBinarySHA256: originalSHA, OverlayBinaryPath: candidate.binary, OverlayBinarySize: overlaySize,
		OverlayBinarySHA256: overlaySHA, OverlayExecutableIdentity: candidate.identity,
		RunBuildContext: "linux/amd64", RunToolchain: "go1.26.1", StatusValidationError: errorText(statusErr),
		SnapshotReadError: errorText(snapshotErr), RunCloseError: errorText(runCloseErr),
		SnapshotPathExpectedAbsent: filepath.Join(workRoot, "package-init-panic-run-981", "snapshot.json"),
		Commands:                   make([]packageInitializerCommandEvidence, 0, len(specs)),
	}
	for index, spec := range specs {
		result := results[index]
		stdoutName := fmt.Sprintf("initializer-command-%02d.stdout", index+1)
		stderrName := fmt.Sprintf("initializer-command-%02d.stderr", index+1)
		stdoutPath := filepath.Join(workRoot, stdoutName)
		stderrPath := filepath.Join(workRoot, stderrName)
		if err := os.WriteFile(stdoutPath, result.Stdout, 0o600); err != nil {
			return fmt.Errorf("write initializer stdout %d: %w", index+1, err)
		}
		if err := os.WriteFile(stderrPath, result.Stderr, 0o600); err != nil {
			return fmt.Errorf("write initializer stderr %d: %w", index+1, err)
		}
		stdoutSize, stdoutSHA, err := fileSizeAndSHA256(stdoutPath)
		if err != nil {
			return fmt.Errorf("read back initializer stdout %d: %w", index+1, err)
		}
		stderrSize, stderrSHA, err := fileSizeAndSHA256(stderrPath)
		if err != nil {
			return fmt.Errorf("read back initializer stderr %d: %w", index+1, err)
		}
		diagnostics.Commands = append(diagnostics.Commands, packageInitializerCommandEvidence{
			Index: index + 1, Path: spec.Path, Args: append([]string(nil), spec.Args...), Dir: spec.Dir, Env: append([]string(nil), spec.Env...),
			TimeoutNanoseconds: int64(spec.Timeout), OutputLimit: spec.OutputLimit, ArtifactBinding: spec.Artifact != nil,
			Started: result.Started, StartError: errorText(result.StartErr), ExitCode: result.ExitCode, Signal: result.Signal,
			TimedOut: result.TimedOut, Canceled: result.Canceled, WaitError: errorText(result.WaitErr), CleanupError: errorText(result.CleanupErr),
			StdoutPath: stdoutName, StdoutSize: int(stdoutSize), StdoutSHA256: stdoutSHA, StdoutTruncated: result.StdoutTruncated,
			StderrPath: stderrName, StderrSize: int(stderrSize), StderrSHA256: stderrSHA, StderrTruncated: result.StderrTruncated,
			ArtifactStatusPresent: result.ArtifactStatus != nil, ArtifactStatusError: errorText(result.ArtifactStatusErr),
		})
	}
	encoded, err := json.MarshalIndent(diagnostics, "", "  ")
	if err != nil {
		return err
	}
	encoded = append(encoded, '\n')
	if err := os.WriteFile(diagnosticPath, encoded, 0o600); err != nil {
		return err
	}
	readback, err := os.ReadFile(diagnosticPath)
	if err != nil {
		return err
	}
	if !bytes.Equal(readback, encoded) {
		return errors.New("package initializer diagnostics changed during readback")
	}
	return nil
}

func scratchTempDir(t *testing.T, prefix string) string {
	return scratchTempDirWithRetention(t, prefix, false)
}

func scratchTempDirWithRetention(t *testing.T, prefix string, retain bool) string {
	t.Helper()
	base := scratchTestRoot(t)
	if err := os.MkdirAll(base, 0o700); err != nil {
		t.Fatal(err)
	}
	path, err := os.MkdirTemp(base, prefix)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if retain {
			info, err := os.Lstat(path)
			if err != nil || !info.IsDir() {
				t.Errorf("retained package initializer work root missing at cleanup boundary: path=%q info=%v err=%v", path, info, err)
			}
			return
		}
		if err := os.RemoveAll(path); err != nil && !errors.Is(err, os.ErrNotExist) {
			t.Errorf("remove scratch fixture: %v", err)
		}
	})
	return path
}

func scratchTestRoot(t testing.TB) string {
	t.Helper()
	root := os.Getenv("JOURNAL_COVERAGE_TEST_SCRATCH_ROOT")
	if !filepath.IsAbs(root) {
		t.Fatal("launcher must provide an absolute JOURNAL_COVERAGE_TEST_SCRATCH_ROOT")
	}
	return root
}

func testGoBinary(t testing.TB) string {
	t.Helper()
	path := os.Getenv("JOURNAL_COVERAGE_TEST_GO")
	if !filepath.IsAbs(path) {
		t.Fatal("launcher must provide an absolute JOURNAL_COVERAGE_TEST_GO")
	}
	return path
}

func testGitBinary(t testing.TB) string {
	t.Helper()
	path := os.Getenv("JOURNAL_COVERAGE_TEST_GIT")
	if !filepath.IsAbs(path) {
		t.Fatal("launcher must provide an absolute JOURNAL_COVERAGE_TEST_GIT")
	}
	return path
}

func testChildEnvironment(t testing.TB, goos, goarch, work string) []string {
	t.Helper()
	if !filepath.IsAbs(work) {
		t.Fatalf("child work directory is not absolute: %q", work)
	}
	goCache := os.Getenv("GOCACHE")
	moduleCache := os.Getenv("GOMODCACHE")
	home := os.Getenv("HOME")
	if !filepath.IsAbs(goCache) || !filepath.IsAbs(moduleCache) || !filepath.IsAbs(home) {
		t.Fatal("launcher must provide absolute owned Go caches and HOME")
	}
	for _, dir := range []string{work, goCache, moduleCache, home} {
		if err := os.MkdirAll(dir, 0o700); err != nil {
			t.Fatalf("create owned test directory %s: %v", dir, err)
		}
	}
	path := os.Getenv("JOURNAL_COVERAGE_TEST_PATH")
	if path == "" || strings.Contains(path, string(os.PathListSeparator)+string(os.PathListSeparator)) {
		t.Fatal("launcher must provide a nonempty explicit JOURNAL_COVERAGE_TEST_PATH")
	}
	return ExplicitChildEnvironment(goos, goarch, work, goCache, moduleCache, home, path)
}

func testExecutable(t testing.TB, name string) string {
	t.Helper()
	path, err := resolveTestExecutable(os.Getenv("JOURNAL_COVERAGE_TEST_PATH"), name)
	if err != nil {
		t.Fatalf("launcher PATH does not contain a canonical executable %s: %v", name, err)
	}
	return path
}

func resolveTestExecutable(pathList, name string) (string, error) {
	if filepath.Ext(name) == "" && os.PathSeparator == '\\' {
		name += ".exe"
	}
	if name == "" || filepath.IsAbs(name) || filepath.Base(name) != name {
		return "", fmt.Errorf("executable name must be a single path element: %q", name)
	}
	if pathList == "" {
		return "", errors.New("explicit executable path is required")
	}
	dirs := filepath.SplitList(pathList)
	for _, dir := range dirs {
		if dir == "" || !filepath.IsAbs(dir) {
			return "", fmt.Errorf("executable path entry must be nonempty and absolute: %q", dir)
		}
	}
	for _, dir := range dirs {
		candidate := filepath.Join(dir, name)
		resolved, err := filepath.EvalSymlinks(candidate)
		if err != nil {
			continue
		}
		if !filepath.IsAbs(resolved) {
			return "", fmt.Errorf("resolved executable path is not absolute: %q", resolved)
		}
		info, err := os.Lstat(resolved)
		if err != nil || !info.Mode().IsRegular() || info.Mode().Perm()&0o111 == 0 {
			continue
		}
		return resolved, nil
	}
	return "", fmt.Errorf("no regular executable named %q in the explicit path", name)
}

func fixtureDataRootForTest() string {
	root, err := os.Getwd()
	if err != nil {
		panic(err)
	}
	return filepath.Join(root, "testdata")
}
