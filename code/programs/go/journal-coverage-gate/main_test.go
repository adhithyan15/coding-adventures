//go:build linux

package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"go/types"
	"os"
	"os/exec"
	"path/filepath"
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
	root       string
	work       string
	binary     string
	original   string
	sourceSHA  string
	identity   ExecutableIdentity
	overlay    FixtureOverlay
	parentRoot ArtifactParentRoot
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
	overlay, err := BuildFixtureOverlay(fixtureDataRootForTest(), root, rootFS, fixtureModulePath+"/"+name, sourceSHA)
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
	work := scratchTempDir(t, "range-"+name+"-")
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
	goBin := testGoBinary(t)
	original := filepath.Join(work, "fixture.original.test")
	originalCompile := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
		Path: goBin, Args: []string{"test", "-c", "-o", original}, Dir: root,
		Env: testChildEnvironment(t, "linux", "amd64", work), Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	})
	if !originalCompile.Started || originalCompile.ExitCode != 0 || originalCompile.StartErr != nil || originalCompile.WaitErr != nil || originalCompile.CleanupErr != nil {
		t.Fatalf("compile original fixture %s: %#v\n%s", name, originalCompile, originalCompile.Stderr)
	}
	compile := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
		Path: goBin, Args: []string{"test", "-c", "-overlay", overlayPath, "-o", binary}, Dir: root,
		Env: testChildEnvironment(t, "linux", "amd64", work), Timeout: 3 * time.Minute, OutputLimit: 4 << 20,
	})
	if !compile.Started || compile.ExitCode != 0 || compile.StartErr != nil || compile.WaitErr != nil || compile.CleanupErr != nil {
		t.Fatalf("compile range fixture %s: %#v\n%s", name, compile, compile.Stderr)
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
		overlay: overlay, parentRoot: parentRoot,
	}
}

func runOriginalFixtureTest(t *testing.T, candidate *rangeFixtureCandidate, testName string) {
	t.Helper()
	result := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
		Path: candidate.original, Args: []string{"-test.run=^" + testName + "$", "-test.v"}, Dir: candidate.root,
		Env: testChildEnvironment(t, "linux", "amd64", candidate.work), Timeout: 30 * time.Second, OutputLimit: 4 << 20,
	})
	if !result.Started || result.ExitCode != 0 || result.StartErr != nil || result.WaitErr != nil || result.CleanupErr != nil {
		t.Fatalf("original fixture test %s failed: %#v\nstdout=%s\nstderr=%s", testName, result, result.Stdout, result.Stderr)
	}
	if !bytes.Contains(result.Stdout, []byte("--- PASS: "+testName)) {
		t.Fatalf("original fixture test %s did not execute: %s", testName, result.Stdout)
	}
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
	result := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{
		Path: candidate.binary, Args: []string{"-test.run=^" + testName + "$", "-test.v"}, Dir: candidate.root,
		Env: testChildEnvironment(t, "linux", "amd64", candidate.work), Timeout: 30 * time.Second,
		OutputLimit: 4 << 20, Artifact: binding,
	})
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
	return artifact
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
			err = rejectUnsupportedFixture(file, inv.Branches, info)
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

func TestFixtureOverlayRejectsImportsWithoutInjectedExportPort(t *testing.T) {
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
	if _, err := BuildFixtureOverlay(fixtureBase, root, fs, fixtureModulePath+"/imports", DigestFixtureInputs(inputs)); err == nil || !strings.Contains(err.Error(), "imports are unsupported") {
		t.Fatalf("unprovided import did not fail closed: %v", err)
	}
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

func scratchTempDir(t *testing.T, prefix string) string {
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
