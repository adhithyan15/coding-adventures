package main

// A Starlark BUILD_windows is validated by the evaluator, not by the Windows
// line rules (#24238). The evaluation is the step a Windows run takes, with the
// OS passed in (evaluatePlatformBuilds).

import (
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

const docstringBuildWindows = "\"\"\"\nWhat this package is.\n\"\"\"\n" +
	"load(\"r.star\", \"go_library\")\n\n_targets = [go_library(\"ok\")]\n"

func windowsValidatorRepo(t *testing.T, buildWindows string) string {
	t.Helper()
	root := failClosedRepo(t, map[string]string{"doc": plain})
	addBuildFile(t, root, "doc", "BUILD_windows", buildWindows)
	writeFixture(t, root, map[string]string{"r.star": "def go_library(name):\n    return {\"rule\": \"go_library\", \"name\": name}\n"})
	failClosedGit(t, root, "add", "-A")
	failClosedGit(t, root, "commit", "-qm", "windows")
	return root
}

// windowsView is the repository's packages as a Windows runner evaluates them.
func windowsView(t *testing.T, root string) discovery.Package {
	t.Helper()
	packages, err := discovery.DiscoverPackagesAllPlatforms(filepath.Join(root, "code"))
	if err != nil {
		t.Fatal(err)
	}
	view := packagesForPlatform(packages, "windows")
	if panicked := evaluatePlatformBuilds(view, "windows", root, false); panicked != nil {
		t.Fatal(panicked.err)
	}
	if len(view) != 1 {
		t.Fatalf("packages: %d", len(view))
	}
	return view[0]
}

func TestStarlarkBuildWindowsWithADocstringValidatesAndBuilds(t *testing.T) {
	root := windowsValidatorRepo(t, docstringBuildWindows)
	code, output := runCLI(t, noHash, "-root", root, "-force", "-dry-run", "-ci-gates", "")
	if code != 0 || strings.Contains(output, "unclosed") {
		t.Fatalf("exit %d\n%s", code, output)
	}
	pkg := windowsView(t, root)
	if !pkg.IsStarlark || pkg.EvalError != "" || len(pkg.BuildCommands) == 0 {
		t.Fatalf("not built through Starlark: starlark=%v error=%q commands=%q", pkg.IsStarlark, pkg.EvalError, pkg.BuildCommands)
	}
}

func TestBrokenStarlarkBuildWindowsStillFailsClosed(t *testing.T) {
	for code, content := range map[string]string{
		"STARLARK_EVAL_FAILED": "\"\"\"\nunterminated\nload(\"r.star\", \"go_library\")\n",
		"STARLARK_NO_TARGETS":  "\"\"\"\ndoc\n\"\"\"\nload(\"r.star\", \"go_library\")\n",
	} {
		t.Run(code, func(t *testing.T) {
			pkg := windowsView(t, windowsValidatorRepo(t, content))
			if !strings.HasPrefix(pkg.EvalError, code+": ") || len(pkg.BuildCommands) != 0 {
				t.Fatalf("error=%q commands=%q", pkg.EvalError, pkg.BuildCommands)
			}
		})
	}
}

func TestShellBuildWindowsWithAnUnclosedQuoteIsStillRejected(t *testing.T) {
	root := windowsValidatorRepo(t, "echo \"unclosed\n")
	code, output := runCLI(t, noHash, "-root", root, "-force", "-dry-run", "-ci-gates", "")
	if code == 0 {
		t.Fatalf("exit 0\n%s", output)
	}
	requireOutput(t, output, "BUILD_windows line 1", "unclosed")
}
