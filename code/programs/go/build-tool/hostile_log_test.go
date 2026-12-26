package main

// Hostile names, end to end: every message the build tool prints from a
// package name, a path, git or Starlark must leave the CI runner with nothing
// to obey (#22687; package logtext explains the two command spellings). Each
// test plants the payload and then reads the output the way the runner does.

import (
	"bytes"
	"errors"
	"flag"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// hostileName carries every attack: a line feed and a carriage return that
// would start a command line, the anywhere-in-a-line form, and the command
// that would mute the rest of the log. It has no "/", so it can name a
// directory.
const hostileName = "x\n::error::LF\r::stop-commands::CR ##[error]LEGACY"

// assertNoHostileCommands reads output as the runner does: CR and LF both end
// a line, lines between a stop line and its resume line are quoted, and any
// other line that starts with "::" or holds "##[" is obeyed. The only command
// the build tool itself prints on these paths is its ::warning.
func assertNoHostileCommands(t *testing.T, output string) {
	t.Helper()
	token := ""
	for _, line := range strings.FieldsFunc(output, func(r rune) bool { return r == '\r' || r == '\n' }) {
		switch trimmed := strings.TrimSpace(line); {
		case token != "":
			if trimmed == "::"+token+"::" {
				token = ""
			}
		case strings.HasPrefix(trimmed, "::stop-commands::") && len(trimmed) == len("::stop-commands::")+32:
			token = strings.TrimPrefix(trimmed, "::stop-commands::")
		// Its data is data: the runner reads a line that starts with a
		// well-formed command as that command only.
		case strings.HasPrefix(trimmed, "::warning title=build-tool "):
		case strings.HasPrefix(trimmed, "::") || strings.Contains(line, "##["):
			t.Errorf("the runner would obey %q in:\n%s", line, output)
		}
	}
	if token != "" {
		t.Errorf("a quoted block was never closed:\n%s", output)
	}
}

// hostileRepo writes files under a fresh repository root and commits them.
// Windows cannot hold these names, so the callers are skipped there.
func hostileRepo(t *testing.T, files map[string]string) string {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("Windows file names cannot hold line breaks or colons")
	}
	root := t.TempDir()
	for path, content := range files {
		full := filepath.Join(root, filepath.FromSlash(path))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, args := range [][]string{
		{"init", "-q"},
		{"add", "."},
		{"-c", "user.name=Fixture Test", "-c", "user.email=fixture@example.invalid", "commit", "-qm", "baseline"},
	} {
		cmd := exec.Command("git", args...)
		cmd.Dir = root
		if output, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v: %s", args, err, output)
		}
	}
	return root
}

// runCLI runs the real CLI on a GitHub Actions "runner" and returns its exit
// code with standard output and standard error together.
func runCLI(t *testing.T, hash func(discovery.Package) (string, error), args ...string) (int, string) {
	t.Helper()
	t.Setenv("GITHUB_ACTIONS", "true")
	sink, err := os.Create(filepath.Join(t.TempDir(), "log"))
	if err != nil {
		t.Fatal(err)
	}
	originalArgs, originalFlags, originalStderr, originalStdout := os.Args, flag.CommandLine, os.Stderr, os.Stdout
	originalClosedLanguage := planClosedLanguage
	flag.CommandLine = flag.NewFlagSet("build-tool-test", flag.ContinueOnError)
	os.Args = append([]string{"build-tool"}, args...)
	os.Stderr, os.Stdout = sink, sink
	defer func() {
		os.Args, flag.CommandLine, os.Stderr, os.Stdout = originalArgs, originalFlags, originalStderr, originalStdout
		planClosedLanguage = originalClosedLanguage
	}()
	code := runWithPackageHasher(hash)
	sink.Close()
	return code, string(mustReadFile(t, sink.Name()))
}

func noHash(discovery.Package) (string, error) { return "hash", nil }

func requireOutput(t *testing.T, output string, wants ...string) {
	t.Helper()
	for _, want := range wants {
		if !strings.Contains(output, want) {
			t.Errorf("output lacks %q:\n%s", want, output)
		}
	}
}

func TestHostileStarlarkFailureIsInert(t *testing.T) {
	root := hostileRepo(t, map[string]string{
		"code/packages/python/" + hostileName + "/BUILD": "def broken(:\n",
	})
	_, output := runCLI(t, noHash, "-root", root, "-force", "-dry-run", "-ci-gates", "")
	requireOutput(t, output, "Warning: Starlark eval failed for ", `\n:\:error:\:LF`)
	assertNoHostileCommands(t, output)
}

// A runtime error makes the VM panic, and Go prints a panic's message raw.
func TestHostileStarlarkPanicIsInertAndStillFails(t *testing.T) {
	root := hostileRepo(t, map[string]string{
		"code/packages/python/pkg/BUILD": "def broken():\n    return {}[\"a\\n::error::x ##[error]y\"]\nbroken()\n",
	})
	code, output := runCLI(t, noHash, "-root", root, "-force", "-dry-run", "-ci-gates", "")
	if code != 2 {
		t.Errorf("exit %d, want 2 (an unrecovered panic's code)", code)
	}
	requireOutput(t, output, "Error: Starlark eval panicked for python/pkg: ")
	assertNoHostileCommands(t, output)
}

// A ref git cannot resolve makes git complain (quoted, through gitrunner).
// One the adapter refuses is repeated by reportGitDiffFailure (escaped).
func TestHostileGitStderrAndDiffFailureAreInert(t *testing.T) {
	root := hostileRepo(t, map[string]string{
		"code/packages/python/pkg/BUILD": "python -m pytest\n",
	})
	_, output := runCLI(t, noHash, "-root", root, "-diff-base", "no-such-ref", "-dry-run", "-ci-gates", "")
	if !regexp.MustCompile("::stop-commands::[0-9a-f]{32}\nfatal: ").MatchString(output) {
		t.Errorf("git's standard error is not quoted:\n%s", output)
	}
	assertNoHostileCommands(t, output)

	_, output = runCLI(t, noHash, "-root", root, "-diff-base", "no##[error]ref", "-dry-run", "-ci-gates", "")
	requireOutput(t, output, "ERROR: Git diff against no##\\[error]ref failed")
	assertNoHostileCommands(t, output)
}

func TestHostileDiffFailureErrorTextIsInert(t *testing.T) {
	var log, annotations bytes.Buffer
	reportGitDiffFailure(&log, &annotations, true, "base\n::error::x", errors.New("fatal: a\r::stop-commands::b\n##[error]c"))
	assertNoHostileCommands(t, log.String()+annotations.String())
}

func TestHostileValidatorErrorsAreQuoted(t *testing.T) {
	root := hostileRepo(t, map[string]string{
		"code/packages/python/pkg/BUILD":                    "python -m pytest\n",
		"code/packages/rust/" + hostileName + "/Cargo.toml": "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
		"code/packages/rust/" + hostileName + "/src/lib.rs": "",
	})
	code, output := runCLI(t, noHash, "-root", root, "-force", "-dry-run", "-ci-gates", "", "-validate-build-files")
	if code != 1 {
		t.Errorf("exit %d, want 1", code)
	}
	// Quoted, not rewritten: the reader still sees the list as written.
	requireOutput(t, output, "orphan-crate validation failed:\n  - ", "::stop-commands::CR")
	assertNoHostileCommands(t, output)
}

func TestHostileHashFailureIsInert(t *testing.T) {
	root := hostileRepo(t, map[string]string{
		"code/packages/python/" + hostileName + "/BUILD": "python -m pytest\n",
	})
	code, output := runCLI(t, func(discovery.Package) (string, error) { return "", errors.New("no") },
		"-root", root, "-force", "-dry-run", "-ci-gates", "")
	if code != 2 {
		t.Errorf("exit %d, want 2", code)
	}
	requireOutput(t, output, "HASH_PACKAGE_FAILED", `##\[error]LEGACY`)
	assertNoHostileCommands(t, output)
}

// captureStderr runs f with standard error redirected to a file.
func captureStderr(t *testing.T, f func()) string {
	t.Helper()
	sink, err := os.Create(filepath.Join(t.TempDir(), "stderr"))
	if err != nil {
		t.Fatal(err)
	}
	original := os.Stderr
	os.Stderr = sink
	defer func() { os.Stderr = original }()
	f()
	sink.Close()
	return string(mustReadFile(t, sink.Name()))
}

func TestHostileKilnErrorsAreInert(t *testing.T) {
	root := t.TempDir()
	// A relative path cannot be made relative to an absolute root, and a
	// package outside the root cannot be exported. Both errors name it.
	outside := t.TempDir()
	if err := os.WriteFile(filepath.Join(outside, "BUILD"), []byte("exit 0\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	relative := []discovery.Package{{Name: hostileName, Path: hostileName, Language: "python"}}
	elsewhere := []discovery.Package{{Name: hostileName, Path: outside, Language: "python"}}
	// A directory cannot be overwritten, so both writes fail with an error
	// naming the output path. The path need not exist for Windows' sake.
	blocked := filepath.Join(root, "out##[error]dir")
	if err := os.Mkdir(blocked, 0o755); err != nil {
		t.Fatal(err)
	}
	ordinary := []discovery.Package{{Name: "python/pkg", Path: filepath.Join(root, "code", "packages", "python", "pkg"), Language: "python"}}
	for name, emit := range map[string]func() int{
		"graph build": func() int { return emitKilnLegacyGraph(relative, root, filepath.Join(root, "g.json"), false) },
		"steps build": func() int { return emitKilnLegacySteps(elsewhere, root, filepath.Join(root, "s.json")) },
		"graph write": func() int { return emitKilnLegacyGraph(ordinary, root, blocked, false) },
		"steps write": func() int { return emitKilnLegacySteps(ordinary, root, blocked) },
	} {
		t.Run(name, func(t *testing.T) {
			var code int
			output := captureStderr(t, func() { code = emit() })
			if code != 1 {
				t.Errorf("exit %d, want 1:\n%s", code, output)
			}
			requireOutput(t, output, "Kiln legacy ", `\[error]`)
			assertNoHostileCommands(t, output)
		})
	}
}
