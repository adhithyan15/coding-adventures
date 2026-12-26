package gitdiff

// Issue #22197: the two passes here that still run git directly (the
// BUILD-front -G marker pass and the CI-workflow patch) run the git the
// composer resolved, with the environment it built from nothing. Before,
// each ran a bare "git" that searched PATH again and inherited the build
// tool's environment, so GIT_DIR or GIT_OBJECT_DIRECTORY could point it at
// another repository's history: git then succeeded with a smaller (or a
// different) answer.
//
// The real repository's branch adds a platform-unsupported marker to a
// BUILD front and makes a shared ci.yml edit. The decoy has the same files
// with base == HEAD, so every diff in it is empty and succeeds. A plain git
// proves each redirect is live (the negative control); then the build
// tool's passes run with the redirect set in the test's own environment.

import (
	"context"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	"github.com/adhithyan15/coding-adventures/code/packages/go/source-control/simulated"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/pkgmeta"
)

const (
	envFront        = "p/BUILD"
	envFrontBase    = "cargo build\n"
	envFrontMarked  = "cargo build\necho " + pkgmeta.UnsupportedMarker + "NO_X -- skipped\n"
	envWorkflowBase = "jobs:\n  build:\n    runs-on: ubuntu-latest\n"
	envWorkflowHead = "jobs:\n  build:\n    runs-on: ubuntu-24.04\n"
)

// envRepo makes a repository in a fresh directory with one commit holding
// files, and a branch "base" at it. Auto gc and maintenance are off, so no
// detached git outlives the test.
func envRepo(t *testing.T, files map[string]string) (dir string, git func(args ...string) string) {
	t.Helper()
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("git is not installed")
	}
	dir = t.TempDir()
	git = func(args ...string) string {
		t.Helper()
		cmd := exec.Command("git", append([]string{
			"-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false",
			"-c", "gc.auto=0", "-c", "maintenance.auto=false",
		}, args...)...)
		cmd.Dir = dir
		out, err := cmd.CombinedOutput()
		if err != nil {
			t.Fatalf("git %v: %v: %s", args, err, out)
		}
		return strings.TrimSpace(string(out))
	}
	git("init", "-q")
	writeFiles(t, dir, files)
	git("add", "-A")
	git("commit", "-qm", "base")
	git("branch", "base")
	return dir, git
}

func writeFiles(t *testing.T, dir string, files map[string]string) {
	t.Helper()
	for rel, body := range files {
		path := filepath.Join(dir, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
}

// markerAndWorkflowRepo is the real repository: HEAD adds the marker line
// to p/BUILD and changes ci.yml's runs-on (a shared edit).
func markerAndWorkflowRepo(t *testing.T) string {
	t.Helper()
	dir, git := envRepo(t, map[string]string{envFront: envFrontBase, CIWorkflowPath: envWorkflowBase})
	writeFiles(t, dir, map[string]string{envFront: envFrontMarked, CIWorkflowPath: envWorkflowHead})
	git("commit", "-qam", "mark p and edit ci.yml")
	return dir
}

// plainWithEnv runs a plain git (found on PATH, the test's environment plus
// extra) in dir and returns its output; it fails the test if git fails.
func plainWithEnv(t *testing.T, dir string, extra []string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", args...)
	cmd.Dir = dir
	cmd.Env = append(os.Environ(), extra...)
	out, err := cmd.Output()
	if err != nil {
		t.Fatalf("git %v with %v: %v", args, extra, err)
	}
	return string(out)
}

func setEnv(t *testing.T, env []string) {
	t.Helper()
	for _, kv := range env {
		k, v, _ := strings.Cut(kv, "=")
		t.Setenv(k, v)
	}
}

// The -G marker pass, end to end through the production assembly
// (gitSource fills Source.Git), ignores an inherited GIT_DIR.
func TestMarkerPassIgnoresAnInheritedRepository(t *testing.T) {
	repo := markerAndWorkflowRepo(t)
	decoy, _ := envRepo(t, map[string]string{envFront: envFrontBase, CIWorkflowPath: envWorkflowBase})
	redirect := []string{"GIT_DIR=" + filepath.Join(decoy, ".git"), "GIT_WORK_TREE=" + decoy}
	marker := []string{"diff", "--name-only", "-z", "-G", pkgmeta.UnsupportedMarker, "base...HEAD", "--"}
	// Controls: the marker change is visible plainly, and the redirect hides
	// it while git still succeeds.
	if out := plainWithEnv(t, repo, nil, marker...); !strings.Contains(out, envFront) {
		t.Fatalf("control: plain -G = %q", out)
	}
	if out := plainWithEnv(t, repo, redirect, marker...); out != "" {
		t.Fatalf("negative control: the redirected -G still listed %q", out)
	}

	setEnv(t, redirect)
	src := gitSource(t, repo)
	if src.Git.Program == "" {
		t.Fatal("the production assembly gave the marker pass no git")
	}
	// The pass on its own, then through GetChangedFilesWithStatus with a
	// simulated port answer (so only the pass runs git).
	got := withMarkerTouchedFronts(context.Background(), src.Git, repo, "base", []string{envFront}, ChangeStatuses{envFront: 'M'})
	if got[envFront] != StatusOrdinary {
		t.Fatalf("marker pass under an inherited GIT_DIR = %v; want %s ordinary", got, envFront)
	}
	set, err := sc.NewChangeSet([]sc.Change{{Path: envFront, Kind: sc.Modified}}, sc.DefaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	_, statuses, err := GetChangedFilesWithStatus(context.Background(), Source{Provider: &simulated.Provider{Answer: set}, Git: src.Git}, repo, "base")
	if err != nil || statuses[envFront] != StatusOrdinary {
		t.Fatalf("GetChangedFilesWithStatus = %v, %v; want %s ordinary", statuses, err, envFront)
	}
}

// The CI-workflow patch ignores an inherited GIT_DIR, and an inherited
// GIT_OBJECT_DIRECTORY (which makes git fail, and the answer every
// toolchain instead of the shared edit's full rebuild).
func TestCIWorkflowPatchIgnoresAnInheritedRepository(t *testing.T) {
	repo := markerAndWorkflowRepo(t)
	decoy, _ := envRepo(t, map[string]string{envFront: envFrontBase, CIWorkflowPath: envWorkflowBase})
	git := hostGit(t, repo)
	if !AnalyzeCIWorkflowChanges(git, repo, "base").RequiresFullRebuild {
		t.Fatal("control: the runs-on edit did not force a full rebuild")
	}
	patch := []string{"diff", "--unified=0", "base...HEAD", "--", CIWorkflowPath}
	redirects := map[string][]string{
		"GIT_DIR+GIT_WORK_TREE": {"GIT_DIR=" + filepath.Join(decoy, ".git"), "GIT_WORK_TREE=" + decoy},
		"GIT_OBJECT_DIRECTORY":  {"GIT_OBJECT_DIRECTORY=" + filepath.Join(decoy, ".git", "objects")},
	}
	// Negative controls: the first hides the edit while git succeeds; the
	// second makes git fail.
	if out := plainWithEnv(t, repo, redirects["GIT_DIR+GIT_WORK_TREE"], patch...); out != "" {
		t.Fatalf("negative control: the redirected patch = %q", out)
	}
	cmd := exec.Command("git", patch...)
	cmd.Dir = repo
	cmd.Env = append(os.Environ(), redirects["GIT_OBJECT_DIRECTORY"]...)
	if out, err := cmd.Output(); err == nil {
		t.Fatalf("negative control: git answered from the decoy's objects: %q", out)
	}
	for name, env := range redirects {
		t.Run(name, func(t *testing.T) {
			setEnv(t, env)
			change := AnalyzeCIWorkflowChanges(git, repo, "base")
			if !change.RequiresFullRebuild {
				t.Fatalf("under an inherited %s the shared ci.yml edit read as %+v", name, change)
			}
		})
	}
}

// Both passes run the injected program, never a git found on PATH.
func TestDirectPassesRunTheInjectedProgram(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the wrapper and the planted git are POSIX shell scripts")
	}
	repo := markerAndWorkflowRepo(t)
	real := hostGit(t, repo)
	scripts := t.TempDir()
	injected, planted := filepath.Join(scripts, "injected-ran"), filepath.Join(scripts, "planted-ran")
	wrapper := filepath.Join(scripts, "git-wrapper")
	if err := os.WriteFile(wrapper, []byte("#!/bin/sh\n: > '"+injected+"'\nexec '"+real.Program+"' \"$@\"\n"), 0o755); err != nil {
		t.Fatal(err)
	}
	bin := t.TempDir()
	if err := os.WriteFile(filepath.Join(bin, "git"), []byte("#!/bin/sh\n: > '"+planted+"'\nexit 0\n"), 0o755); err != nil {
		t.Fatal(err)
	}
	t.Setenv("PATH", bin+string(os.PathListSeparator)+os.Getenv("PATH"))
	git := gitexec.Git{Program: wrapper, Env: real.Env}
	ran := func(what string) {
		t.Helper()
		if _, err := os.Stat(injected); err != nil {
			t.Errorf("%s did not run the injected program", what)
		}
		if err := os.Remove(injected); err != nil && !errors.Is(err, os.ErrNotExist) {
			t.Fatal(err)
		}
		if _, err := os.Stat(planted); err == nil {
			t.Fatalf("%s ran the git planted on PATH", what)
		}
	}
	if got := withMarkerTouchedFronts(context.Background(), git, repo, "base", []string{envFront}, ChangeStatuses{envFront: 'M'}); got[envFront] != StatusOrdinary {
		t.Errorf("marker pass through the wrapper = %v", got)
	}
	ran("the marker pass")
	// Through GetChangedFilesWithStatus, which must hand Source.Git to the
	// pass (the port's answer is simulated, so only the pass runs git).
	set, err := sc.NewChangeSet([]sc.Change{{Path: envFront, Kind: sc.Modified}}, sc.DefaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, statuses, err := GetChangedFilesWithStatus(context.Background(), Source{Provider: &simulated.Provider{Answer: set}, Git: git}, repo, "base"); err != nil || statuses[envFront] != StatusOrdinary {
		t.Errorf("GetChangedFilesWithStatus through the wrapper = %v, %v", statuses, err)
	}
	ran("GetChangedFilesWithStatus's marker pass")
	if !AnalyzeCIWorkflowChanges(git, repo, "base").RequiresFullRebuild {
		t.Error("ci.yml patch through the wrapper missed the shared edit")
	}
	ran("the CI-workflow patch")
}

// The zero gitexec.Git (no git from the composer) fails both passes
// closed: every changed front is ordinary, every toolchain is selected.
func TestDirectPassesFailClosedWithoutAGit(t *testing.T) {
	repo := markerAndWorkflowRepo(t)
	if got := withMarkerTouchedFronts(context.Background(), gitexec.Git{}, repo, "base", []string{"q/BUILD"}, ChangeStatuses{"q/BUILD": 'M'}); got["q/BUILD"] != StatusOrdinary {
		t.Errorf("marker pass without a git = %v", got)
	}
	if _, err := getFileDiff(gitexec.Git{}, repo, "base", CIWorkflowPath); !errors.Is(err, gitexec.ErrNoProgram) {
		t.Errorf("patch without a git: %v, want ErrNoProgram", err)
	}
	if change := AnalyzeCIWorkflowChanges(gitexec.Git{}, repo, "base"); change.RequiresFullRebuild || len(change.Toolchains) != len(ciWorkflowToolchainMarkers) {
		t.Errorf("ci.yml without a git = %+v, want every toolchain", change)
	}
}
