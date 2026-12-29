package validator

// Line-based shell rules must not read a Starlark BUILD file, whichever
// platform's file it is, and must still read every shell one (#24238).

import (
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// docstringStarlark is Starlark whose lines every shell rule would dislike:
// an odd number of `"` on a line, `name=` in command position under cmd, a
// cpanm bootstrap without --notest, and a macOS cabal line.
const docstringStarlark = `"""
A "docstring.
"""
load("r.star", "go_library")

_targets = [go_library(name="x")]
# the next string is data, not a command
NOTE = """
cabal test
cpanm Test2::V0
"""
`

func TestWindowsBuildLinesSkipsAStarlarkFile(t *testing.T) {
	pkg := haskellPackage(t, "go", map[string]string{"BUILD": "go test ./...\n", "BUILD_windows": "\xEF\xBB\xBF" + docstringStarlark})
	if problems := validateWindowsBuildLines([]discovery.Package{pkg}); len(problems) != 0 {
		t.Fatalf("expected no problems, got %v", problems)
	}
}

func TestWindowsBuildLinesReadsAShellFileBesideAStarlarkBuild(t *testing.T) {
	pkg := haskellPackage(t, "go", map[string]string{"BUILD": docstringStarlark, "BUILD_windows": "echo \"unclosed\n"})
	pkg.IsStarlark = true // the file this host selected
	problems := validateWindowsBuildLines([]discovery.Package{pkg})
	if len(problems) != 1 || !strings.Contains(problems[0], "unclosed") {
		t.Fatalf("expected the unclosed quote, got %v", problems)
	}
}

func TestShellLineRulesClassifyEachFile(t *testing.T) {
	cases := []struct {
		name, language string
		rule           func(*reader, []discovery.Package) []string
		file, shell    string
	}{
		{"env assignment", "go", validateWindowsEnvAssignments, "BUILD", "(cd x && A=b go test)\n"},
		{"perl", "perl", validatePerlBuildFiles, "BUILD_windows", "cpanm Test2::V0\n"},
		{"haskell", "haskell", validateHaskellDarwinLinker, "BUILD_mac", "cabal test\n"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			starlark := haskellPackage(t, c.language, map[string]string{c.file: docstringStarlark})
			if problems := c.rule(readerFor(starlark), []discovery.Package{starlark}); len(problems) != 0 {
				t.Errorf("Starlark file: %v", problems)
			}
			shell := haskellPackage(t, c.language, map[string]string{c.file: c.shell})
			if problems := c.rule(readerFor(shell), []discovery.Package{shell}); len(problems) != 1 {
				t.Errorf("shell file: %v", problems)
			}
		})
	}
}

func TestLuaDoesNotCompareBuildWithAStarlarkBuildWindows(t *testing.T) {
	shell := "cd ../sib && luarocks make --local sib.rockspec\n"
	pkg := haskellPackage(t, "lua", map[string]string{"BUILD": shell, "BUILD_windows": docstringStarlark})
	if problems := validateLuaIsolatedBuildFiles(readerFor(pkg), []discovery.Package{pkg}); len(problems) != 0 {
		t.Errorf("Starlark BUILD_windows: %v", problems)
	}
	pkg = haskellPackage(t, "lua", map[string]string{"BUILD": shell, "BUILD_windows": "echo nothing\n"})
	if problems := validateLuaIsolatedBuildFiles(readerFor(pkg), []discovery.Package{pkg}); len(problems) == 0 {
		t.Error("shell BUILD_windows: the missing sibling install was not reported")
	}
}
