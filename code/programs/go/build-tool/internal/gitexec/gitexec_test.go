package gitexec

import (
	"context"
	"errors"
	"go/ast"
	"go/parser"
	"go/token"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"strconv"
	"strings"
	"testing"
)

func TestArgs(t *testing.T) {
	global := []string{
		"--no-pager", "--work-tree=.", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null",
		"-c", "diff.submodule=short", "-c", "core.alternateRefsCommand=",
		"-c", "credential.helper=", "-c", "core.askPass=",
		"-c", "core.commitGraph=false", "-c", "advice.graftFileDeprecated=false",
	}
	cases := []struct {
		sub  string
		args []string
		want []string
	}{
		{"diff", []string{"--name-only", "a...b", "--"}, append(append([]string{}, global...),
			"diff", "--no-ext-diff", "--no-textconv", "--submodule=short",
			"--ignore-submodules=none", "--no-color", "--text", "--no-relative",
			"--inter-hunk-context=0", "--name-only", "a...b", "--",
		)},
		{"ls-files", []string{"-z"}, append(append([]string{}, global...), "ls-files", "-z")},
	}
	for _, c := range cases {
		if got := Args(c.sub, c.args...); !reflect.DeepEqual(got, c.want) {
			t.Errorf("Args(%s) = %q", c.sub, got)
		}
	}
}

// absGit is an absolute program path on every platform. It is never run.
//
// The file exists, and on Windows it is named git.exe: there exec.Command
// checks an absolute path against PATHEXT and records an error for a file
// it cannot find (resolveGit only ever hands it an existing .exe).
func absGit(t *testing.T) string {
	t.Helper()
	name := "git"
	if runtime.GOOS == "windows" {
		name = "git.exe"
	}
	path := filepath.Join(t.TempDir(), "bin", name)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, nil, 0o755); err != nil {
		t.Fatal(err)
	}
	return path
}

// lastValues maps each key to its last value, as Go's exec reads a
// duplicated key.
func lastValues(env []string) map[string]string {
	last := map[string]string{}
	for _, kv := range env {
		k, v, _ := strings.Cut(kv, "=")
		last[k] = v
	}
	return last
}

// Issue #22197: the environment is the composer's, plus the hardening,
// and nothing from the build tool's own environment.
func TestEnvironmentIsTheComposersNotTheProcesss(t *testing.T) {
	for _, kv := range [][2]string{
		{"GIT_DIR", "/elsewhere/.git"}, {"GIT_INDEX_FILE", "/elsewhere/index"},
		{"GIT_WORK_TREE", "/elsewhere"}, {"GIT_CONFIG_PARAMETERS", "'core.fsmonitor'='/x'"},
		{"GIT_EXEC_PATH", "/elsewhere/libexec"}, {"GIT_ALLOW_PROTOCOL", "file:https:ext"},
		{"GIT_TERMINAL_PROMPT", "1"}, {"GIT_NO_LAZY_FETCH", "0"},
	} {
		t.Setenv(kv[0], kv[1])
	}
	g := Git{Program: absGit(t), Env: []string{"LC_ALL=C", "GIT_ALLOW_PROTOCOL=file", "GIT_TEST_COMMIT_GRAPH=1"}}
	env := g.Environment()
	last := lastValues(env)
	for _, k := range []string{"GIT_DIR", "GIT_INDEX_FILE", "GIT_WORK_TREE", "GIT_CONFIG_PARAMETERS", "GIT_EXEC_PATH", "PATH", "HOME"} {
		if v, ok := last[k]; ok {
			t.Errorf("%s=%q reached git's environment", k, v)
		}
	}
	// The composer's own entries are kept, and the hardening comes after
	// them, so it wins.
	for k, want := range map[string]string{
		"LC_ALL": "C", "GIT_NO_LAZY_FETCH": "1", "GIT_ALLOW_PROTOCOL": "", "GIT_TERMINAL_PROMPT": "0", "GIT_OPTIONAL_LOCKS": "0",
		"GIT_NO_REPLACE_OBJECTS": "1", "GIT_GRAFT_FILE": "/dev/null", "GIT_TEST_COMMIT_GRAPH": "0",
	} {
		if got, ok := last[k]; !ok || got != want {
			t.Errorf("%s = %q, want %q", k, got, want)
		}
	}
	// A copy: changing it changes neither g nor the next command.
	env[0] = "X=1"
	if g.Env[0] != "LC_ALL=C" || g.Environment()[0] != "LC_ALL=C" {
		t.Error("Environment shares its backing array with g.Env")
	}
}

func TestCommandRunsTheGivenProgram(t *testing.T) {
	g := Git{Program: absGit(t), Env: []string{"LC_ALL=C"}}
	cmd := g.Command("/repo", "diff", "x")
	if cmd.Path != g.Program || cmd.Err != nil || cmd.Dir != "/repo" ||
		!reflect.DeepEqual(cmd.Args[1:], Args("diff", "x")) || !reflect.DeepEqual(cmd.Env, g.Environment()) {
		t.Errorf("Command = %+v", cmd)
	}
}

// A nil Env is empty, never "inherit everything" (which is what a nil
// exec.Cmd.Env means).
func TestNilEnvIsEmptyNotInherited(t *testing.T) {
	t.Setenv("GIT_DIR", "/elsewhere/.git")
	cmd := Git{Program: absGit(t)}.Command("/repo", "ls-files")
	if cmd.Env == nil || !reflect.DeepEqual(cmd.Env, hardenedEnv) {
		t.Errorf("env = %q, want exactly the hardening", cmd.Env)
	}
}

// The zero Git, or one with a relative Program, fails closed with
// ErrNoProgram, and never searches PATH: a "git" planted on PATH does not
// run.
func TestNoAbsoluteProgramFailsClosedWithoutAPathLookup(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the planted program is a POSIX shell script")
	}
	bin := t.TempDir()
	marker := filepath.Join(t.TempDir(), "ran")
	if err := os.WriteFile(filepath.Join(bin, "git"), []byte("#!/bin/sh\n: > '"+marker+"'\n"), 0o755); err != nil {
		t.Fatal(err)
	}
	t.Setenv("PATH", bin)
	for _, program := range []string{"", "git", "./git", filepath.Join("bin", "git")} {
		cmd := Git{Program: program}.Command(bin, "ls-files")
		if err := cmd.Run(); !errors.Is(err, ErrNoProgram) {
			t.Errorf("Program %q: Run = %v, want ErrNoProgram", program, err)
		}
		if _, err := (Git{Program: program}).CommandContext(context.Background(), bin, "diff").Output(); !errors.Is(err, ErrNoProgram) {
			t.Errorf("Program %q: Output = %v, want ErrNoProgram", program, err)
		}
	}
	if _, err := os.Stat(marker); err == nil {
		t.Fatal("a git on PATH ran")
	}
	// Control: the planted program is live when named absolutely.
	if err := (Git{Program: filepath.Join(bin, "git")}).Command(bin, "ls-files").Run(); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(marker); err != nil {
		t.Fatal("control: the planted program did not run")
	}
}

// TestNoOtherGitDoor is a ratchet: outside this package, no non-test file
// in the build tool may start git itself. Every git command must come from
// Git.Command, so none can miss the hardening or the composer's program
// and environment. It looks for exec.Command or
// exec.CommandContext whose program argument is the literal "git".
//
// The one other door is internal/gitrunner, the Runner behind the
// source-control port's git adapter (#21781). It names no program: it runs
// the absolute program the adapter chose, with the adapter's hardening, and
// its own test checks that only main imports it.
func TestNoOtherGitDoor(t *testing.T) {
	root := filepath.Join("..", "..")
	checked := 0
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if d.Name() == "testdata" || (d.Name() == "gitexec" && filepath.Base(filepath.Dir(path)) == "internal") {
				return filepath.SkipDir
			}
			return nil
		}
		if !strings.HasSuffix(path, ".go") || strings.HasSuffix(path, "_test.go") {
			return nil
		}
		file, err := parser.ParseFile(token.NewFileSet(), path, nil, 0)
		if err != nil {
			return err
		}
		checked++
		ast.Inspect(file, func(n ast.Node) bool {
			call, ok := n.(*ast.CallExpr)
			if !ok {
				return true
			}
			sel, ok := call.Fun.(*ast.SelectorExpr)
			if !ok || (sel.Sel.Name != "Command" && sel.Sel.Name != "CommandContext") {
				return true
			}
			if pkg, ok := sel.X.(*ast.Ident); !ok || pkg.Name != "exec" {
				return true
			}
			for _, arg := range call.Args {
				if lit, ok := arg.(*ast.BasicLit); ok && lit.Kind == token.STRING {
					if s, _ := strconv.Unquote(lit.Value); s == "git" {
						t.Errorf("%s starts git directly; use gitexec.Git.Command (issues #21793, #22197)", path)
					}
				}
			}
			return true
		})
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	if checked < 40 {
		t.Fatalf("checked only %d files; the walk is not reaching the build tool", checked)
	}
}
