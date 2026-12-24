package main

// Empty diff versus failed diff, end to end.
//
// Change detection has three outcomes (see gitdiff.GetChangedFilesWithStatus):
//
//	Outcome                     | Plan affected_packages | Log
//	----------------------------|------------------------|-----------------------------
//	paths changed               | the affected closure   | "Git diff: N packages changed"
//	empty diff (tree == base)   | [] on every platform   | "nothing to build"
//	git failed                  | null (= everything)    | ERROR on stderr (+ ::warning)
//
// The middle row is the regression these tests pin. An empty diff used to be
// indistinguishable from a failure, so a pull request whose tree had become
// identical to main took the hash-cache fallback, which on a fresh CI runner
// selects every package: three build jobs ran for hours on a PR that changed
// nothing.

import (
	"bytes"
	"flag"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

// mustChangedFiles is change detection, wired exactly as main wires it
// (change_source.go), for fixtures whose diff must succeed: a failure fails
// the test instead of reading as "no change".
func mustChangedFiles(t *testing.T, root, base string) []string {
	t.Helper()
	changed, _, err := detectChanges(newChangeSource(newHostGit(root), root, io.Discard), root, base)
	if err != nil {
		t.Fatalf("GetChangedFiles(%s): %v", base, err)
	}
	return changed
}

// committedLanguagePlanFixture is languagePlanFixture committed to a fresh Git
// repository, with a branch "base" at that commit. HEAD == base, so a diff
// against "base" is empty.
func committedLanguagePlanFixture(t *testing.T) string {
	t.Helper()
	root := languagePlanFixture(t)
	for _, args := range [][]string{
		{"init", "-q"},
		{"add", "."},
		{"-c", "user.name=Fixture Test", "-c", "user.email=fixture@example.invalid", "commit", "-qm", "baseline"},
		{"branch", "base"},
	} {
		cmd := exec.Command("git", args...)
		cmd.Dir = root
		if output, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v: %s", args, err, output)
		}
	}
	return root
}

// emitDiffPlan runs the real CLI, WITHOUT -force, so change detection runs.
// It returns the exit code, the plan file path, and captured stdout/stderr.
func emitDiffPlan(t *testing.T, root, diffBase string) (int, string, string, string) {
	t.Helper()
	tmp := t.TempDir()
	planPath := filepath.Join(tmp, "plan.json")
	stdoutFile, err := os.Create(filepath.Join(tmp, "stdout"))
	if err != nil {
		t.Fatal(err)
	}
	stderrFile, err := os.Create(filepath.Join(tmp, "stderr"))
	if err != nil {
		t.Fatal(err)
	}
	originalArgs, originalFlags, originalStderr, originalStdout := os.Args, flag.CommandLine, os.Stderr, os.Stdout
	originalClosedLanguage := planClosedLanguage
	flag.CommandLine = flag.NewFlagSet("build-tool-test", flag.ContinueOnError)
	os.Args = []string{
		"build-tool", "-root", root, "-diff-base", diffBase,
		"-validate-build-files=false", "-ci-gates", "", "-emit-plan", planPath,
	}
	os.Stderr, os.Stdout = stderrFile, stdoutFile
	code := run()
	os.Args, flag.CommandLine, os.Stderr, os.Stdout = originalArgs, originalFlags, originalStderr, originalStdout
	planClosedLanguage = originalClosedLanguage
	stdoutFile.Close()
	stderrFile.Close()
	stdout, _ := os.ReadFile(stdoutFile.Name())
	stderr, _ := os.ReadFile(stderrFile.Name())
	return code, planPath, string(stdout), string(stderr)
}

func TestEmptyGitDiffEmitsAnEmptyPlan(t *testing.T) {
	t.Setenv("GITHUB_ACTIONS", "true")
	root := committedLanguagePlanFixture(t)
	code, planPath, stdout, stderr := emitDiffPlan(t, root, "base")
	if code != 0 {
		t.Fatalf("exit %d\nstdout:\n%s\nstderr:\n%s", code, stdout, stderr)
	}
	data, err := os.ReadFile(planPath)
	if err != nil {
		t.Fatal(err)
	}
	bp := readPlanBytes(t, data)
	if bp.Force {
		t.Fatal("empty diff produced a forced plan")
	}
	// [] (build nothing), not null (build everything).
	if bp.AffectedPackages == nil || len(bp.AffectedPackages) != 0 {
		t.Fatalf("affected_packages = %#v, want []", bp.AffectedPackages)
	}
	if !bytes.Contains(data, []byte(`"affected_packages": []`)) {
		t.Fatalf("plan JSON does not spell an empty affected list as []:\n%s", data)
	}
	// Every platform must agree with the top level. A platform left at null
	// would build everything on that runner.
	if len(bp.PlatformOverrides) == 0 {
		t.Fatal("plan has no platform overrides to check")
	}
	for goos, state := range bp.PlatformOverrides {
		if state.AffectedPackages == nil || len(state.AffectedPackages) != 0 {
			t.Errorf("%s affected_packages = %#v, want []", goos, state.AffectedPackages)
		}
	}
	if !strings.Contains(stdout, "nothing to build") {
		t.Errorf("stdout does not report an empty selection:\n%s", stdout)
	}
	for _, unwanted := range []string{"falling back to hash-based cache", "::warning"} {
		if strings.Contains(stdout+stderr, unwanted) {
			t.Errorf("empty diff logged %q\nstdout:\n%s\nstderr:\n%s", unwanted, stdout, stderr)
		}
	}
}

func TestFailedGitDiffFallsBackLoudly(t *testing.T) {
	t.Setenv("GITHUB_ACTIONS", "true")
	root := committedLanguagePlanFixture(t)
	code, planPath, stdout, stderr := emitDiffPlan(t, root, "no-such-ref")
	if code != 0 {
		t.Fatalf("exit %d\nstdout:\n%s\nstderr:\n%s", code, stdout, stderr)
	}
	bp := readPlanBytes(t, mustReadFile(t, planPath))
	// The fallback is unchanged: null means "every package".
	if bp.AffectedPackages != nil {
		t.Fatalf("failed diff affected_packages = %#v, want null (everything)", bp.AffectedPackages)
	}
	for _, want := range []string{
		"ERROR: Git diff against no-such-ref failed",
		"no-such-ref", // Git's own explanation is carried through
		"falling back to hash-based cache",
	} {
		if !strings.Contains(stderr, want) {
			t.Errorf("stderr lacks %q:\n%s", want, stderr)
		}
	}
	if !strings.Contains(stdout, "::warning title=build-tool change detection failed::") {
		t.Errorf("stdout lacks the GitHub Actions warning annotation:\n%s", stdout)
	}
	if strings.Contains(stdout, "nothing to build") {
		t.Errorf("a failed diff reported an empty selection:\n%s", stdout)
	}
}

func TestFailedGitDiffWithoutActionsHasNoAnnotation(t *testing.T) {
	t.Setenv("GITHUB_ACTIONS", "")
	root := committedLanguagePlanFixture(t)
	_, _, stdout, stderr := emitDiffPlan(t, root, "no-such-ref")
	if !strings.Contains(stderr, "ERROR: Git diff against no-such-ref failed") {
		t.Errorf("stderr lacks the failure:\n%s", stderr)
	}
	if strings.Contains(stdout+stderr, "::warning") {
		t.Errorf("annotation emitted outside GitHub Actions:\n%s\n%s", stdout, stderr)
	}
}

// Git's stderr is untrusted text inside a workflow command. A newline in it
// must not end the annotation and start a second command.
func TestGitDiffFailureAnnotationIsOneEscapedLine(t *testing.T) {
	var stderr, annotations bytes.Buffer
	injected := errorString("boom\n::error::injected\r100%")
	reportGitDiffFailure(&stderr, &annotations, true, "origin/main", injected)
	got := annotations.String()
	if strings.Count(got, "\n") != 1 || !strings.HasSuffix(got, "\n") {
		t.Fatalf("annotation is not exactly one line: %q", got)
	}
	if !strings.HasPrefix(got, "::warning title=build-tool change detection failed::") {
		t.Fatalf("annotation prefix: %q", got)
	}
	if strings.Contains(got, "\r") || !strings.Contains(got, "boom%0A::error::injected%0D100%25") {
		t.Fatalf("annotation not escaped: %q", got)
	}
	var quiet, none bytes.Buffer
	reportGitDiffFailure(&quiet, &none, false, "origin/main", injected)
	if none.Len() != 0 || !strings.Contains(quiet.String(), "ERROR: Git diff against origin/main failed") {
		t.Fatalf("unannotated report: stderr %q, annotations %q", quiet.String(), none.String())
	}
}

type errorString string

func (e errorString) Error() string { return string(e) }
