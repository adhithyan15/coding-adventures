package gitdiff

// Test wiring for change detection.
//
// Production wires the source-control port in main (change_source.go):
// the git adapter, an absolute git, and internal/gitrunner's Runner. The
// tests in this package that run against a real repository use the same
// three pieces, assembled here, so the hostile-repository tests exercise
// the very path the build tool ships. Tests that mean to test gitdiff's own
// logic use the port's simulated provider instead (port_test.go).

import (
	"context"
	"os/exec"
	"path/filepath"
	"testing"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitrunner"
)

// hostGit is the production assembly of the direct git passes' program
// and environment for repoRoot (main's newHostGit): the git found on PATH,
// resolved, and the adapter's environment built from nothing.
func hostGit(t testing.TB, repoRoot string) gitexec.Git {
	t.Helper()
	found, err := exec.LookPath("git")
	if err != nil {
		t.Skip("git is not installed")
	}
	program, err := filepath.EvalSymlinks(found)
	if err == nil {
		program, err = filepath.Abs(program)
	}
	if err != nil {
		t.Fatal(err)
	}
	env, err := gitadapter.Environment(filepath.Clean(repoRoot))
	if err != nil {
		t.Fatalf("Environment(%s): %v", repoRoot, err)
	}
	return gitexec.Git{Program: program, Env: env}
}

// gitSource is the production assembly for repoRoot: the git adapter on
// the git found on PATH, run by the build tool's own Runner, and the same
// program and environment for the BUILD-front marker pass.
func gitSource(t testing.TB, repoRoot string) Source {
	t.Helper()
	git := hostGit(t, repoRoot)
	return Source{
		Provider: gitadapter.Git{
			Program:  git.Program,
			RepoRoot: filepath.Clean(repoRoot),
			Runner:   gitrunner.Runner{},
			Limits:   sc.DefaultLimits(),
		},
		Git: git,
	}
}

// changedFiles is GetChangedFiles through the production assembly.
func changedFiles(t testing.TB, repoRoot, diffBase string) ([]string, error) {
	t.Helper()
	return GetChangedFiles(context.Background(), gitSource(t, repoRoot), repoRoot, diffBase)
}

// changedWithStatus is GetChangedFilesWithStatus through the production
// assembly.
func changedWithStatus(t testing.TB, repoRoot, diffBase string) ([]string, ChangeStatuses, error) {
	t.Helper()
	return GetChangedFilesWithStatus(context.Background(), gitSource(t, repoRoot), repoRoot, diffBase)
}
