package gitrunner

// The Runner contract, tested clause by clause with small POSIX programs
// standing in for git (the contract is about how a process is started, not
// about git). Each test that guards against inheriting or leaking has a
// negative control showing the plain os/exec default would fail it.

import (
	"bytes"
	"context"
	"errors"
	"go/parser"
	"go/token"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"testing"
	"time"

	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
)

func shell(t *testing.T) string {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("the stand-in programs are POSIX shell commands")
	}
	sh, err := exec.LookPath("sh")
	if err != nil {
		t.Skip("no sh")
	}
	abs, err := filepath.Abs(sh)
	if err != nil {
		t.Fatal(err)
	}
	return abs
}

func command(sh, script string) gitadapter.Command {
	return gitadapter.Command{Program: sh, Args: []string{"-c", script}, Dir: "/", MaxStdoutBytes: 1 << 16}
}

func TestEnvironmentIsExactlyTheCommands(t *testing.T) {
	sh := shell(t)
	t.Setenv("BUILD_TOOL_GITRUNNER_LEAK", "inherited")
	cmd := command(sh, `echo "[$BUILD_TOOL_GITRUNNER_LEAK][$ONLY]"`)
	cmd.Env = []string{"ONLY=given"}
	res, err := Runner{}.Run(context.Background(), cmd)
	if err != nil || string(res.Stdout) != "[][given]\n" {
		t.Fatalf("environment = %q, %v", res.Stdout, err)
	}
	// An empty environment stays empty. The negative control: exec's own
	// default for a nil Env inherits the build tool's environment.
	cmd.Env = nil
	res, err = Runner{}.Run(context.Background(), cmd)
	if err != nil || string(res.Stdout) != "[][]\n" {
		t.Fatalf("nil environment = %q, %v", res.Stdout, err)
	}
	plain := exec.Command(sh, cmd.Args...)
	if out, _ := plain.Output(); !strings.Contains(string(out), "inherited") {
		t.Fatalf("negative control: exec with a nil Env did not inherit: %q", out)
	}
	// The command's slice is copied, not shared.
	env := []string{"ONLY=x"}
	cmd.Env = env
	if _, err := (Runner{}).Run(context.Background(), cmd); err != nil || env[0] != "ONLY=x" {
		t.Fatalf("environment changed: %v %v", env, err)
	}
}

func TestDirectoryAndStdin(t *testing.T) {
	sh := shell(t)
	dir := t.TempDir()
	cmd := command(sh, `pwd; cat`)
	cmd.Dir = dir
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	res, err := Runner{}.Run(ctx, cmd)
	want, _ := filepath.EvalSymlinks(dir)
	got := strings.TrimSpace(string(res.Stdout))
	if resolved, _ := filepath.EvalSymlinks(got); err != nil || resolved != want {
		t.Fatalf("pwd = %q (%v), want %q; cat must read an empty stdin and return", got, err, want)
	}
}

func TestOutputIsBoundedNeverTruncated(t *testing.T) {
	sh := shell(t)
	cmd := command(sh, `printf 0123456789`)
	cmd.MaxStdoutBytes = 10
	if res, err := (Runner{}).Run(context.Background(), cmd); err != nil || string(res.Stdout) != "0123456789" {
		t.Fatalf("exactly the limit = %q, %v", res.Stdout, err)
	}
	cmd.MaxStdoutBytes = 9
	res, err := Runner{}.Run(context.Background(), cmd)
	if !errors.Is(err, ErrTooMuchOutput) || res.Stdout != nil {
		t.Fatalf("over the limit = %q, %v; want ErrTooMuchOutput and no output", res.Stdout, err)
	}
	// A flood is cut off without waiting for it to finish.
	cmd = command(sh, `yes`)
	cmd.MaxStdoutBytes = 4096
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()
	if _, err := (Runner{}).Run(ctx, cmd); !errors.Is(err, ErrTooMuchOutput) {
		t.Fatalf("flood = %v", err)
	}
}

func TestExitStatusAndDiagnostics(t *testing.T) {
	sh := shell(t)
	var diag bytes.Buffer
	cmd := command(sh, `echo out; echo 'fatal: bad revision' >&2; exit 128`)
	res, err := Runner{Diagnostics: &diag}.Run(context.Background(), cmd)
	// A failed run still returns its (bounded) output: the adapter checks
	// that "no merge base" printed nothing, which an empty Stdout would
	// otherwise pass vacuously. It also says git was not quiet.
	if err != nil || res.ExitCode != 128 || string(res.Stdout) != "out\n" || res.Quiet {
		t.Fatalf("failure = %+v, %v", res, err)
	}
	cmd = command(sh, `echo out; exit 1`)
	if res, err := (Runner{}).Run(context.Background(), cmd); err != nil || res.ExitCode != 1 ||
		string(res.Stdout) != "out\n" || !res.Quiet {
		t.Fatalf("a quiet failure with output = %+v, %v", res, err)
	}
	cmd = command(sh, `printf 0123456789; exit 1`)
	cmd.MaxStdoutBytes = 9
	if res, err := (Runner{}).Run(context.Background(), cmd); !errors.Is(err, ErrTooMuchOutput) || res.Stdout != nil {
		t.Fatalf("a failure over the limit = %+v, %v; want ErrTooMuchOutput", res, err)
	}
	if diag.String() != "fatal: bad revision\n" {
		t.Fatalf("diagnostics = %q", diag.String())
	}
	// Bounded, and ended with a newline.
	diag.Reset()
	cmd = command(sh, `head -c 5000 /dev/zero | tr '\0' x >&2; exit 1`)
	if _, err := (Runner{Diagnostics: &diag}).Run(context.Background(), cmd); err != nil {
		t.Fatal(err)
	}
	if diag.Len() != MaxDiagnosticBytes+1 || !strings.HasSuffix(diag.String(), "x\n") {
		t.Fatalf("bounded diagnostics: %d bytes", diag.Len())
	}
	// Past the bound, git keeps writing to a pipe that is still read: it is
	// neither stopped by a broken pipe nor blocked, so it reaches its own
	// exit status.
	diag.Reset()
	cmd = command(sh, `head -c 200000 /dev/zero >&2 || exit 9; exit 4`)
	if res, err := (Runner{Diagnostics: &diag}).Run(context.Background(), cmd); err != nil || res.ExitCode != 4 {
		t.Fatalf("a chatty failure = %+v, %v; want its own exit status 4", res, err)
	}
	// A successful run's standard error is dropped; nil Diagnostics is fine.
	diag.Reset()
	cmd = command(sh, `echo warning >&2; echo ok`)
	if res, err := (Runner{Diagnostics: &diag}).Run(context.Background(), cmd); err != nil || string(res.Stdout) != "ok\n" ||
		diag.Len() != 0 || res.Quiet {
		t.Fatalf("success = %+v %v, diagnostics %q", res, err, diag.String())
	}
	// Quiet means not one byte reached standard error, even past the bound.
	if res, err := (Runner{}).Run(context.Background(), command(sh, `echo ok`)); err != nil || !res.Quiet {
		t.Fatalf("a quiet success = %+v, %v", res, err)
	}
	cmd = command(sh, `printf %0600d 0 >&2; head -c 1 /dev/zero >&2`)
	if res, err := (Runner{}).Run(context.Background(), cmd); err != nil || res.Quiet {
		t.Fatalf("stderr past the bound = %+v, %v; want not quiet", res, err)
	}
	if _, err := (Runner{}).Run(context.Background(), command(sh, `echo x >&2; exit 3`)); err != nil {
		t.Fatal(err)
	}
}

func TestContextEndsTheProcess(t *testing.T) {
	sh := shell(t)
	ctx, cancel := context.WithTimeout(context.Background(), 200*time.Millisecond)
	defer cancel()
	start := time.Now()
	_, err := Runner{}.Run(ctx, command(sh, `sleep 30`))
	if !errors.Is(err, context.DeadlineExceeded) || time.Since(start) > 10*time.Second {
		t.Fatalf("hung process: %v after %v", err, time.Since(start))
	}
}

func TestStartFailure(t *testing.T) {
	missing := filepath.Join(t.TempDir(), "no-such-git")
	_, err := Runner{}.Run(context.Background(), gitadapter.Command{Program: missing, Dir: "/", MaxStdoutBytes: 10})
	if err == nil || errors.Is(err, ErrTooMuchOutput) {
		t.Fatalf("missing program: %v", err)
	}
	if _, statErr := os.Stat(missing); statErr == nil {
		t.Fatal("the program exists")
	}
}

// TestOnlyTheComposerImportsTheRunnerAndAdapter: the Runner holds process
// authority and the adapter names git, so only the composer (package main
// at the build tool's root) may import either. Reusable packages depend on
// the port alone (KILN19 §2, CLAUDE.md 16-18). Tests may import them, as
// test composers, and the Runner may import the adapter whose interface it
// implements.
func TestOnlyTheComposerImportsTheRunnerAndAdapter(t *testing.T) {
	root := filepath.Join("..", "..")
	guarded := map[string]bool{
		"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitrunner": true,
		"github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git":            true,
	}
	importers := 0
	err := filepath.WalkDir(root, func(path string, d os.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if d.Name() == "testdata" {
				return filepath.SkipDir
			}
			return nil
		}
		if !strings.HasSuffix(path, ".go") || strings.HasSuffix(path, "_test.go") {
			return nil
		}
		file, err := parser.ParseFile(token.NewFileSet(), path, nil, parser.ImportsOnly)
		if err != nil {
			return err
		}
		for _, imp := range file.Imports {
			name, _ := strconv.Unquote(imp.Path.Value)
			if !guarded[name] {
				continue
			}
			// The Runner itself implements the adapter's Runner interface.
			self := filepath.Base(filepath.Dir(path)) == "gitrunner"
			if !self && (filepath.Dir(path) != root || file.Name.Name != "main") {
				t.Errorf("%s imports %s; only the composer (package main) may", path, name)
			}
			importers++
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	if importers < 2 {
		t.Fatalf("found %d composer imports; the walk is not reaching main", importers)
	}
}
