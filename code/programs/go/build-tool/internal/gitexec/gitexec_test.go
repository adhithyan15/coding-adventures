package gitexec

import (
	"go/ast"
	"go/parser"
	"go/token"
	"io/fs"
	"path/filepath"
	"reflect"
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

func TestEnvOverridesInheritedValues(t *testing.T) {
	t.Setenv("GIT_ALLOW_PROTOCOL", "file:https:ext")
	t.Setenv("GIT_TERMINAL_PROMPT", "1")
	t.Setenv("GIT_NO_LAZY_FETCH", "0")
	env := Env()
	// Go's exec keeps the last value of a duplicated key, so the hardening
	// must come after the inherited entries.
	last := map[string]string{}
	for _, kv := range env {
		k, v, _ := strings.Cut(kv, "=")
		last[k] = v
	}
	for k, want := range map[string]string{
		"GIT_NO_LAZY_FETCH": "1", "GIT_ALLOW_PROTOCOL": "", "GIT_TERMINAL_PROMPT": "0", "GIT_OPTIONAL_LOCKS": "0",
		"GIT_NO_REPLACE_OBJECTS": "1", "GIT_GRAFT_FILE": "/dev/null", "GIT_TEST_COMMIT_GRAPH": "0",
	} {
		if got, ok := last[k]; !ok || got != want {
			t.Errorf("%s = %q, want %q", k, got, want)
		}
	}
	cmd := Command("/repo", "diff", "x")
	if cmd.Dir != "/repo" || !reflect.DeepEqual(cmd.Args[1:], Args("diff", "x")) || len(cmd.Env) != len(env) {
		t.Errorf("Command = %+v", cmd)
	}
}

// TestNoOtherGitDoor is a ratchet: outside this package, no non-test file
// in the build tool may start git itself. Every git command must come from
// Command, so none can miss the hardening. It looks for exec.Command or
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
						t.Errorf("%s starts git directly; use gitexec.Command (issue #21793)", path)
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
