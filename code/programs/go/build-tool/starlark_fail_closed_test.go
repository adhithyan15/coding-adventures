package main

// A BUILD file that looks like Starlark and does not evaluate fails its
// package. It is never run as shell lines (issue #24203). Each test drives the
// real CLI against a small repository.

import (
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/executor"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
)

// brokenBuilds are BUILD files that are Starlark by their first line and also
// hold a line that a shell would happily run.
var brokenBuilds = map[string]string{
	"def":  "def x || echo SHELL-LINE-RAN > ran.txt\n",
	"rule": "py_library(\necho SHELL-LINE-RAN > ran.txt\n",
}

// okStarlark declares one target; plain is an ordinary shell BUILD.
const (
	okStarlark = "def go_library(name):\n    return {\"rule\": \"go_library\", \"name\": name, \"srcs\": [\"*.go\"], \"deps\": []}\n\n_targets = [go_library(\"ok\")]\n"
	plain      = "echo plain > ran.txt\n"
)

// failClosedGit runs one git command in a fixture repository.
func failClosedGit(t *testing.T, root string, args ...string) {
	t.Helper()
	cmd := exec.Command("git", append([]string{"-c", "user.name=t", "-c", "user.email=t@example.invalid"}, args...)...)
	cmd.Dir = root
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("git %v: %v\n%s", args, err, out)
	}
}

// failClosedRepo commits one Python package per entry of builds: the BUILD
// validators, on by default, read the repository through git.
func failClosedRepo(t *testing.T, builds map[string]string) string {
	t.Helper()
	root := t.TempDir()
	for name, content := range builds {
		dir := filepath.Join(root, "code", "packages", "python", name)
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "BUILD"), []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	failClosedGit(t, root, "init", "-q", "-b", "main")
	failClosedGit(t, root, "add", "-A")
	failClosedGit(t, root, "commit", "-qm", "base")
	return root
}

func requireNotRun(t *testing.T, root, name string) {
	t.Helper()
	if _, err := os.Stat(filepath.Join(root, "code", "packages", "python", name, "ran.txt")); !os.IsNotExist(err) {
		t.Errorf("%s: a line of the broken BUILD ran (ran.txt: %v)", name, err)
	}
}

func TestBrokenStarlarkBuildFailsAndNeverRunsAsShell(t *testing.T) {
	for name, build := range brokenBuilds {
		t.Run(name, func(t *testing.T) {
			root := failClosedRepo(t, map[string]string{name: build})
			code, output := runCLI(t, noHash, "-root", root, "-force", "-ci-gates", "")
			if code != 1 {
				t.Errorf("exit %d, want 1\n%s", code, output)
			}
			requireOutput(t, output,
				"Error: STARLARK_EVAL_FAILED: code/packages/python/"+name+"/BUILD: ",
				"FAILED", "1 failed")
			requireNotRun(t, root, name)
		})
	}
}

func TestDryRunListsABrokenBuildAsAnError(t *testing.T) {
	root := failClosedRepo(t, map[string]string{"bad": brokenBuilds["def"], "plain": plain, "star": okStarlark})
	code, output := runCLI(t, noHash, "-root", root, "-force", "-dry-run", "-ci-gates", "")
	if code != 1 {
		t.Errorf("exit %d, want 1\n%s", code, output)
	}
	requireOutput(t, output, "STARLARK_EVAL_FAILED", "Evaluated 1 Starlark BUILD files", "1 failed | 2 would-build")
	for _, line := range strings.Split(output, "\n") {
		if strings.HasPrefix(line, "python/bad") && strings.Contains(line, "WOULD-BUILD") {
			t.Errorf("listed as buildable: %s", line)
		}
	}
	requireNotRun(t, root, "bad")
}

func TestPlanAndExportRefuseABrokenBuildTheyWouldRun(t *testing.T) {
	root := failClosedRepo(t, map[string]string{"bad": brokenBuilds["def"], "plain": plain})
	for name, args := range map[string][]string{
		"plan":   {"-emit-plan"},
		"export": {"-emit-kiln-graph"},
	} {
		out := filepath.Join(t.TempDir(), "out.json")
		code, output := runCLI(t, noHash, append([]string{"-root", root, "-force", "-ci-gates", ""}, append(args, out)...)...)
		if code != 1 {
			t.Errorf("%s: exit %d, want 1\n%s", name, code, output)
		}
		requireOutput(t, output, "Error: not writing a plan that would run python/bad: STARLARK_EVAL_FAILED: ")
		if _, err := os.Stat(out); !os.IsNotExist(err) {
			t.Errorf("%s: a file was written (%v)", name, err)
		}
	}
	requireNotRun(t, root, "bad")
}

// A broken BUILD that the change does not select does not block the plan. The
// plan still says it is broken, so a worker forced to run it fails.
func TestPlanCarriesAnUnselectedBrokenBuildAsBroken(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the shell BUILD line is POSIX sh")
	}
	root := failClosedRepo(t, map[string]string{"bad": brokenBuilds["def"], "plain": plain})
	if err := os.WriteFile(filepath.Join(root, "code", "packages", "python", "plain", "new.py"), []byte("x = 1\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	failClosedGit(t, root, "add", "-A")
	failClosedGit(t, root, "commit", "-qm", "change plain")

	out := filepath.Join(root, "plan.json")
	code, output := runCLI(t, noHash, "-root", root, "-diff-base", "HEAD^", "-emit-plan", out, "-ci-gates", "")
	if code != 0 {
		t.Fatalf("exit %d\n%s", code, output)
	}
	bp, err := plan.Read(out, boundedFiles(root))
	if err != nil {
		t.Fatal(err)
	}
	for _, entry := range bp.Packages {
		if entry.Name == "python/bad" && (!entry.IsStarlark || len(entry.BuildCommands) != 0 ||
			!strings.HasPrefix(entry.EvalError, "STARLARK_EVAL_FAILED: ")) {
			t.Errorf("plan entry: %+v", entry)
		}
	}

	code, output = runCLI(t, noHash, "-root", root, "-plan-file", out, "-force", "-ci-gates", "")
	if code != 1 {
		t.Errorf("worker: exit %d, want 1\n%s", code, output)
	}
	requireOutput(t, output, "Loaded plan: 2 packages", "STARLARK_EVAL_FAILED", "1 built", "1 failed")
	requireNotRun(t, root, "bad")
}

func TestValidStarlarkAndShellBuildsStillWork(t *testing.T) {
	root := failClosedRepo(t, map[string]string{"star": okStarlark})
	out := filepath.Join(root, "plan.json")
	code, output := runCLI(t, noHash, "-root", root, "-force", "-emit-plan", out, "-ci-gates", "")
	if code != 0 {
		t.Fatalf("exit %d\n%s", code, output)
	}
	bp, err := plan.Read(out, boundedFiles(root))
	if err != nil {
		t.Fatal(err)
	}
	if len(bp.Packages) != 1 || bp.Packages[0].EvalError != "" ||
		!strings.HasPrefix(strings.Join(bp.Packages[0].BuildCommands, ";"), "go build ./...;") {
		t.Errorf("plan: %+v", bp.Packages)
	}

	if runtime.GOOS == "windows" {
		return
	}
	root = failClosedRepo(t, map[string]string{"plain": plain})
	if code, output := runCLI(t, noHash, "-root", root, "-force", "-ci-gates", ""); code != 0 {
		t.Errorf("shell BUILD: exit %d\n%s", code, output)
	}
	if _, err := os.Stat(filepath.Join(root, "code", "packages", "python", "plain", "ran.txt")); err != nil {
		t.Errorf("shell BUILD did not run: %v", err)
	}
}

// The clean-checkout check runs packages through RunPackage, not the executor.
func TestRunPackageFailsABrokenBuild(t *testing.T) {
	result := executor.RunPackage(discovery.Package{Name: "python/bad", Path: t.TempDir(), EvalError: "STARLARK_EVAL_FAILED: x"})
	if result.Status != "failed" || result.ReasonCode != executor.StarlarkEvalFailed || result.StepsRun != 0 {
		t.Errorf("%+v", result)
	}
}
