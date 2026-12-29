package main

// The same rule for platform BUILD files: whichever file supplies a package's
// commands is classified, and if it is Starlark it is that file which is
// evaluated, or the package fails (issue #24203).

import (
	"os"
	"path/filepath"
	"runtime"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
)

// exportGraph runs the export as the CLI does, but without requiring the real
// repository's consumer packages: that is emitKilnLegacyGraph's own parameter.
func exportGraph(t *testing.T, root, out string) int {
	t.Helper()
	packages, err := discovery.DiscoverPackagesAllPlatforms(filepath.Join(root, "code"))
	if err != nil {
		t.Fatal(err)
	}
	if _, panicked := evaluateStarlarkBuilds(packages, root, false, func(string, error) {}); panicked != nil {
		t.Fatal(panicked.err)
	}
	return emitKilnLegacyGraph(packages, root, out, false)
}

// hostBuildFile is the platform BUILD file this host selects; otherBuildFile
// is one another platform selects.
func hostBuildFile() string {
	return map[string]string{"linux": "BUILD_linux", "darwin": "BUILD_mac", "windows": "BUILD_windows"}[runtime.GOOS]
}

func otherBuildFile() string {
	if runtime.GOOS == "windows" {
		return "BUILD_linux"
	}
	return "BUILD_windows"
}

func addBuildFile(t *testing.T, root, name, file, content string) {
	t.Helper()
	if err := os.WriteFile(filepath.Join(root, "code", "packages", "python", name, file), []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

// BUILD declares nothing, so evaluating it in place of the selected file would
// leave that file's lines to run as shell.
func TestTheSelectedPlatformFileIsTheOneEvaluated(t *testing.T) {
	for name, build := range brokenBuilds {
		t.Run(name, func(t *testing.T) {
			root := failClosedRepo(t, map[string]string{name: "# commands are per platform\n"})
			addBuildFile(t, root, name, hostBuildFile(), build)
			for _, mode := range [][]string{{"-dry-run"}, nil} {
				code, output := runCLI(t, noHash, append([]string{"-root", root, "-force", "-ci-gates", ""}, mode...)...)
				if code != 1 {
					t.Errorf("%v: exit %d, want 1\n%s", mode, code, output)
				}
				requireOutput(t, output,
					"Error: STARLARK_EVAL_FAILED: code/packages/python/"+name+"/"+hostBuildFile()+": ", "1 failed")
			}
			requireNotRun(t, root, name)
		})
	}
}

func TestPlanAndExportRefuseABrokenFileOfAnotherPlatform(t *testing.T) {
	root := failClosedRepo(t, map[string]string{"bad": plain})
	addBuildFile(t, root, "bad", otherBuildFile(), brokenBuilds["def"])
	want := "STARLARK_EVAL_FAILED: code/packages/python/bad/" + otherBuildFile() + ": "

	dir := t.TempDir()
	out := filepath.Join(dir, "plan.json")
	code, output := runCLI(t, noHash, "-root", root, "-force", "-emit-plan", out, "-ci-gates", "")
	if code != 1 {
		t.Errorf("plan: exit %d, want 1\n%s", code, output)
	}
	requireOutput(t, output, "Error: not writing a plan that would run python/bad: "+want)

	graph := filepath.Join(dir, "graph.json")
	if code := exportGraph(t, root, graph); code == 0 {
		t.Error("export: exit 0")
	}
	for _, path := range []string{out, graph} {
		if _, err := os.Stat(path); !os.IsNotExist(err) {
			t.Errorf("%s was written (%v)", filepath.Base(path), err)
		}
	}
}

// The planner saw only a plain BUILD. The runner that takes the plan has a
// platform file of its own, and must not run it as shell either. The plan's
// own error text is escaped again when it is read.
func TestPlanWorkerClassifiesItsOwnPlatformFile(t *testing.T) {
	root := failClosedRepo(t, map[string]string{"bad": plain, "told": plain})
	out := filepath.Join(root, "plan.json")
	code, output := runCLI(t, noHash, "-root", root, "-force", "-emit-plan", out, "-ci-gates", "")
	if code != 0 {
		t.Fatalf("plan: exit %d\n%s", code, output)
	}
	bp, err := plan.Read(out, boundedFiles(root))
	if err != nil {
		t.Fatal(err)
	}
	bp.Force = false
	for i := range bp.Packages {
		if bp.Packages[i].Name == "python/told" {
			bp.Packages[i].IsStarlark = true
			bp.Packages[i].EvalError = "STARLARK_EVAL_FAILED: x\n::error::forged"
		}
	}
	if err := plan.Write(bp, out, replacedFiles(root, 0o644)); err != nil {
		t.Fatal(err)
	}
	addBuildFile(t, root, "bad", hostBuildFile(), brokenBuilds["def"])

	code, output = runCLI(t, noHash, "-root", root, "-plan-file", out, "-force", "-ci-gates", "")
	if code != 1 {
		t.Errorf("worker: exit %d, want 1\n%s", code, output)
	}
	requireOutput(t, output, "Loaded plan: 2 packages", "2 failed",
		"STARLARK_EVAL_FAILED: code/packages/python/bad/"+hostBuildFile()+": ", `x\n:\:error:\:forged`)
	requireNotRun(t, root, "bad")
	requireNotRun(t, root, "told")
}

func TestAValidStarlarkPlatformFileStillWorks(t *testing.T) {
	root := failClosedRepo(t, map[string]string{"star": plain})
	addBuildFile(t, root, "star", otherBuildFile(), okStarlark)
	dir := t.TempDir()
	code, output := runCLI(t, noHash, "-root", root, "-force", "-emit-plan", filepath.Join(dir, "plan.json"), "-ci-gates", "")
	if code != 0 {
		t.Errorf("plan: exit %d\n%s", code, output)
	}
	if code := exportGraph(t, root, filepath.Join(dir, "graph.json")); code != 0 {
		t.Errorf("export: exit %d", code)
	}
}
