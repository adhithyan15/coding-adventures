package main

// Tests for the composer's wiring of change detection (change_source.go).

import (
	"bytes"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitdiff"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitrunner"
)

func withLookPath(t *testing.T, fake func(string) (string, error)) {
	t.Helper()
	saved := lookPath
	lookPath = fake
	t.Cleanup(func() { lookPath = saved })
}

// The composer picks the git adapter, an absolute git and the build tool's
// Runner; gitdiff sees only the port.
func TestNewChangeSourceAssemblesTheGitAdapter(t *testing.T) {
	repo := filepath.Join(t.TempDir(), "repo")
	// An absolute path outside the repo on every platform: a POSIX
	// spelling such as /opt/tools/git is relative to the current drive on
	// Windows, and filepath.Abs turns it into D:\opt\tools\git there.
	git := filepath.Join(t.TempDir(), "tools", "git")
	withLookPath(t, func(string) (string, error) { return git, nil })
	var diag bytes.Buffer
	src := newChangeSource(repo, &diag)
	adapter, ok := src.Provider.(gitadapter.Git)
	if !ok {
		t.Fatalf("provider = %T, want gitadapter.Git", src.Provider)
	}
	runner, ok := adapter.Runner.(gitrunner.Runner)
	if !ok || runner.Diagnostics != &diag {
		t.Fatalf("runner = %#v", adapter.Runner)
	}
	if adapter.Program != git || adapter.RepoRoot != repo || adapter.Limits != sc.DefaultLimits() || src.Recorder == nil {
		t.Fatalf("adapter = %+v, recorder %v", adapter, src.Recorder)
	}
}

// No trustworthy git means no provider: detection reports "no provider"
// and the run falls back to building more, as a failed git diff always did.
func TestNoTrustworthyGitMeansNoProvider(t *testing.T) {
	repo := filepath.Join(t.TempDir(), "repo")
	cases := map[string]func(string) (string, error){
		"git not on PATH":         func(string) (string, error) { return "", exec.ErrNotFound },
		"git inside the repo":     func(string) (string, error) { return filepath.Join(repo, "tools", "git"), nil },
		"the repo root itself":    func(string) (string, error) { return repo, nil },
		"case-folded inside":      func(string) (string, error) { return strings.ToUpper(repo) + string(filepath.Separator) + "git", nil },
		"relative PATH entry (.)": func(string) (string, error) { return "", exec.ErrDot },
	}
	for name, fake := range cases {
		withLookPath(t, fake)
		src := newChangeSource(repo, nil)
		if src.Provider != nil {
			t.Errorf("%s: provider %T, want none", name, src.Provider)
			continue
		}
		files, statuses, err := detectChanges(src, repo, "base")
		var diffErr *gitdiff.DiffError
		if files != nil || statuses != nil || !errors.As(err, &diffErr) || diffErr.Outcome != sc.NoProvider {
			t.Errorf("%s: %v %v %v, want no answer (no provider)", name, files, statuses, err)
		}
	}
}

func TestInsideDir(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("POSIX spellings")
	}
	for _, c := range []struct {
		path, dir string
		want      bool
	}{
		{"/work/repo/tools/git", "/work/repo", true},
		{"/work/repo", "/work/repo", true},
		{"/work/Repo/git", "/work/repo", true},
		{"/work/repo2/git", "/work/repo", false},
		{"/usr/bin/git", "/work/repo", false},
		{"/work/git", "/work/repo", false},
		{"/anything", "/", true},
	} {
		if got := insideDir(c.path, c.dir); got != c.want {
			t.Errorf("insideDir(%q, %q) = %v, want %v", c.path, c.dir, got, c.want)
		}
	}
}

// End to end through the real git: an answer, and git's own complaint on
// the diagnostics writer when the base is unknown.
func TestDetectChangesThroughRealGit(t *testing.T) {
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("git is not installed")
	}
	root := t.TempDir()
	run := func(args ...string) {
		t.Helper()
		cmd := exec.Command("git", append([]string{"-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"}, args...)...)
		cmd.Dir = root
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v: %s", args, err, out)
		}
	}
	run("init", "-q")
	if err := os.WriteFile(filepath.Join(root, "a.txt"), []byte("1\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	run("add", ".")
	run("commit", "-qm", "base")
	run("branch", "base")
	if err := os.WriteFile(filepath.Join(root, "b.txt"), []byte("2\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	run("add", ".")
	run("commit", "-qm", "head")

	var diag bytes.Buffer
	files, statuses, err := detectChanges(newChangeSource(root, &diag), root, "base")
	if err != nil || strings.Join(files, ",") != "b.txt" || statuses["b.txt"] != 'A' {
		t.Fatalf("answer = %v %v %v", files, statuses, err)
	}
	files, statuses, err = detectChanges(newChangeSource(root, &diag), root, "no-such-base")
	if files != nil || statuses != nil || err == nil || !strings.Contains(err.Error(), `"no-such-base"`) {
		t.Fatalf("unknown base = %v %v %v", files, statuses, err)
	}
	if !strings.Contains(diag.String(), "no-such-base") {
		t.Fatalf("git's complaint did not reach the diagnostics writer: %q", diag.String())
	}
}
