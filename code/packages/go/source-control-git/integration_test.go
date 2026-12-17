package gitadapter_test

// This file runs the adapter against a real git, with a test-only Runner
// built on os/exec. The shipped package starts no process; only tests and
// composers do.
//
// The repository under test plants a hostile .git/config: diff.external, a
// textconv driver and core.fsmonitor all point at a script that leaves a
// marker file when it runs. A plain "git diff A B" is the negative control:
// it must run the script, proving the trap is live. The adapter's command
// must then answer correctly without the script ever running.

import (
	"bytes"
	"context"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"runtime"
	"testing"
	"time"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
)

// execRunner runs a Command exactly: absolute program, given directory,
// complete environment, bounded output.
type execRunner struct{}

type limitedBuffer struct {
	buf   bytes.Buffer
	limit int
	over  bool
}

func (l *limitedBuffer) Write(p []byte) (int, error) {
	if l.buf.Len()+len(p) > l.limit {
		l.over = true
		return 0, errors.New("output limit")
	}
	return l.buf.Write(p)
}

func (execRunner) Run(ctx context.Context, c gitadapter.Command) (gitadapter.Result, error) {
	cmd := exec.CommandContext(ctx, c.Program, c.Args...)
	cmd.Dir = c.Dir
	cmd.Env = c.Env
	out := &limitedBuffer{limit: c.MaxStdoutBytes}
	cmd.Stdout = out
	err := cmd.Run()
	if out.over {
		return gitadapter.Result{}, errors.New("output limit")
	}
	var exit *exec.ExitError
	if errors.As(err, &exit) {
		return gitadapter.Result{ExitCode: exit.ExitCode()}, nil
	}
	if err != nil {
		return gitadapter.Result{}, err
	}
	return gitadapter.Result{Stdout: out.buf.Bytes()}, nil
}

func gitOrSkip(t *testing.T) string {
	t.Helper()
	if runtime.GOOS == "windows" {
		// The planted hook is a POSIX shell script. The adapter's hardening
		// is the same on Windows; this test's trap is not portable.
		t.Skip("the hostile-config trap uses a POSIX shell script")
	}
	git, err := exec.LookPath("git")
	if err != nil {
		t.Skip("git is not installed")
	}
	abs, err := filepath.Abs(git)
	if err != nil {
		t.Fatal(err)
	}
	return abs
}

func run(t *testing.T, dir string, env []string, name string, args ...string) string {
	t.Helper()
	cmd := exec.Command(name, args...)
	cmd.Dir = dir
	cmd.Env = env
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("%s %v: %v\n%s", name, args, err, out)
	}
	return string(bytes.TrimSpace(out))
}

func TestRealGitHostileConfig(t *testing.T) {
	git := gitOrSkip(t)
	dir := t.TempDir()
	repo := filepath.Join(dir, "repo")
	marker := filepath.Join(dir, "hook-ran")
	hook := filepath.Join(dir, "hook.sh")
	if err := os.WriteFile(hook, []byte("#!/bin/sh\ntouch '"+marker+"'\nexit 0\n"), 0o755); err != nil {
		t.Fatal(err)
	}
	env := []string{"GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_GLOBAL=/dev/null", "LC_ALL=C", "PATH=" + os.Getenv("PATH")}
	if err := os.Mkdir(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	g := func(args ...string) string {
		return run(t, repo, env, git, append([]string{"-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"}, args...)...)
	}
	g("init", "-q", "-b", "main")
	write := func(name, body string) {
		p := filepath.Join(repo, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("keep.txt", "same\n")
	write("edit.txt", "one\n")
	write("gone.txt", "bye\n")
	write("move/old.txt", "a body long enough to be detected as a rename\n")
	write("dir with space/a b.txt", "x\n")
	g("add", "-A")
	g("commit", "-q", "-m", "base")
	base := g("rev-parse", "HEAD")

	write("edit.txt", "two\n")
	write("dir with space/a b.txt", "y\n")
	write("new.txt", "hi\n")
	if err := os.Remove(filepath.Join(repo, "gone.txt")); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(filepath.Join(repo, "move", "old.txt"), filepath.Join(repo, "move", "new.txt")); err != nil {
		t.Fatal(err)
	}
	g("add", "-A")
	g("commit", "-q", "-m", "head")
	head := g("rev-parse", "HEAD")

	// Plant the trap after the commits, so only reads can trip it.
	g("config", "diff.external", hook)
	g("config", "core.fsmonitor", hook)
	g("config", "diff.trap.textconv", hook)
	write(".git/info/attributes", "* diff=trap\n")
	g("config", "diff.renames", "copies")
	g("config", "diff.relative", "true")

	// Negative control: an ordinary patch diff runs the planted program.
	run(t, repo, env, git, "--no-pager", "diff", base, head)
	if _, err := os.Stat(marker); err != nil {
		t.Fatalf("negative control: the trap did not fire, so this test proves nothing (%v)", err)
	}
	if err := os.Remove(marker); err != nil {
		t.Fatal(err)
	}

	adapter := gitadapter.Git{Program: git, RepoRoot: repo, Runner: execRunner{}, Limits: sc.DefaultLimits()}
	set, err := adapter.Changes(context.Background(), q(t, base, head))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(marker); err == nil {
		t.Fatal("the adapter's git ran a program named by the repository's config")
	}
	want := []sc.Change{
		{Path: "dir with space/a b.txt", Kind: sc.Modified},
		{Path: "edit.txt", Kind: sc.Modified},
		{Path: "gone.txt", Kind: sc.Deleted},
		{Path: "move/new.txt", Kind: sc.Added},
		{Path: "move/old.txt", Kind: sc.Deleted},
		{Path: "new.txt", Kind: sc.Added},
	}
	if !reflect.DeepEqual(set.Changes(), want) {
		t.Fatalf("changes = %v", set.Changes())
	}

	// Same history, reached through branch names: the same answer.
	g("branch", "-f", "base-branch", base)
	byName, err := adapter.Changes(context.Background(), q(t, "base-branch", "main"))
	if err != nil || !reflect.DeepEqual(byName.Changes(), want) {
		t.Fatalf("by name: %v %v", byName.Changes(), err)
	}

	// An unknown revision is a git failure, and the port falls back.
	_, outcome := sc.ChangesOrEverything(context.Background(), adapter, q(t, "no-such-branch", "main"), sc.DefaultLimits(), nil)
	if outcome != sc.ProviderFailed {
		t.Fatalf("unknown revision outcome = %v", outcome)
	}

	// A deadline that has passed stops git.
	ctx, cancel := context.WithTimeout(context.Background(), time.Nanosecond)
	defer cancel()
	time.Sleep(time.Millisecond)
	if _, err := adapter.Changes(ctx, q(t, base, head)); err == nil {
		t.Fatal("expired context still answered")
	}
}
