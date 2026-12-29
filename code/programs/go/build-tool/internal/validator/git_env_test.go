package validator

// Issue #22197: the ls-files validators run the git the composer resolved,
// with the environment it built from nothing. Before, each ran a bare "git"
// that searched PATH again and inherited the build tool's environment, so
// GIT_INDEX_FILE or GIT_DIR could point it at another index: ls-files then
// succeeded with a smaller answer, and a violation passed.
//
// Each test below plants the violation in a real repository, proves the
// redirect is live with a plain git (the negative control), and then runs
// the validator with the redirect set in the test's own environment.

import (
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
)

// hostGit is the production assembly for repoRoot (main's newHostGit): the
// git found on PATH with its symlinks resolved, and the source-control
// adapter's environment built from nothing.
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

// violatingRepo is a repository whose index breaks all three validators:
// a tracked node_modules file, a BUILD that executes evidence/, and a
// script that runs another package's BUILD front.
func violatingRepo(t *testing.T) (root string, packages []discovery.Package) {
	t.Helper()
	root = newGitRepo(t)
	writeTree(t, root, map[string]string{
		"code/packages/lua/a/BUILD":       "luarocks make\n",
		"code/packages/lua/b/BUILD":       "luarocks make\n",
		"code/packages/lua/b/tools/go.sh": "cd ../a && sh BUILD\n",
		"code/packages/rust/bad/BUILD":    "sh evidence/run.sh\n",
	})
	trackFile(t, root, "code/packages/typescript/example/node_modules/dependency/index.js")
	plainGit(t, root, nil, "add", ".")
	return root, frontPackages(root, "a", "b")
}

// plainGit runs git as tests always have: found on PATH, with the test's
// environment plus extra entries. It is the negative control.
func plainGit(t *testing.T, dir string, extra []string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", args...)
	cmd.Dir = dir
	cmd.Env = append(os.Environ(), extra...)
	out, err := cmd.Output()
	if err != nil {
		t.Fatalf("git %v: %v", args, err)
	}
	return string(out)
}

// redirects are environments that make a plain "git ls-files" in the
// violating repository list nothing: another, empty index; or another,
// empty repository.
func redirects(t *testing.T, root string) map[string][]string {
	t.Helper()
	emptyIndex := filepath.Join(t.TempDir(), "index")
	plainGit(t, root, []string{"GIT_INDEX_FILE=" + emptyIndex}, "read-tree", "--empty")
	decoy := newGitRepo(t)
	return map[string][]string{
		"GIT_INDEX_FILE":        {"GIT_INDEX_FILE=" + emptyIndex},
		"GIT_DIR+GIT_WORK_TREE": {"GIT_DIR=" + filepath.Join(decoy, ".git"), "GIT_WORK_TREE=" + decoy},
	}
}

// validators are the three ls-files validators, each expected to fail on
// the violating repository.
func validators(packages []discovery.Package) map[string]func(gitexec.Git, string) error {
	return map[string]func(gitexec.Git, string) error{
		"ValidateNoTrackedNodeModules": ValidateNoTrackedNodeModules,
		"ValidateNoExecutedMetadata": func(git gitexec.Git, root string) error {
			return ValidateNoExecutedMetadata(git, root, DiskFiles(root))
		},
		"ValidateBuildFrontInvocations": func(git gitexec.Git, root string) error {
			return ValidateBuildFrontInvocations(git, root, DiskFiles(root), packages)
		},
	}
}

func TestValidatorsIgnoreAnInheritedIndexOrRepository(t *testing.T) {
	root, packages := violatingRepo(t)
	git := hostGit(t, root)
	for name, env := range redirects(t, root) {
		// Negative control: the redirect is live for a plain git.
		if out := plainGit(t, root, env, "ls-files", "-z"); out != "" {
			t.Fatalf("%s: negative control: a plain ls-files still listed %q", name, out)
		}
		t.Run(name, func(t *testing.T) {
			for _, kv := range env {
				k, v, _ := strings.Cut(kv, "=")
				t.Setenv(k, v)
			}
			for vname, validate := range validators(packages) {
				if err := validate(git, root); err == nil {
					t.Errorf("%s passed: the inherited %s hid the violation", vname, name)
				}
			}
		})
	}
	// And without any redirect, all three fail for the planted violation.
	for vname, validate := range validators(packages) {
		if err := validate(git, root); err == nil || !strings.Contains(err.Error(), "code/packages/") {
			t.Errorf("%s = %v, want the planted violation", vname, err)
		}
	}
}

// Each validator runs the injected program, never a git found on PATH.
func TestValidatorsRunTheInjectedProgram(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the wrapper and the planted git are POSIX shell scripts")
	}
	root, packages := violatingRepo(t)
	real := hostGit(t, root)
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
	for vname, validate := range validators(packages) {
		if err := os.Remove(injected); err != nil && !errors.Is(err, os.ErrNotExist) {
			t.Fatal(err)
		}
		if err := validate(git, root); err == nil {
			t.Errorf("%s passed through the wrapper", vname)
		}
		if _, err := os.Stat(injected); err != nil {
			t.Errorf("%s did not run the injected program", vname)
		}
		if _, err := os.Stat(planted); err == nil {
			t.Fatalf("%s ran the git planted on PATH", vname)
		}
	}
}

// No git from the composer fails every validator: a validation that could
// not look is not a pass.
func TestValidatorsFailWithoutAGit(t *testing.T) {
	root, packages := violatingRepo(t)
	writeTree(t, root, map[string]string{"code/packages/rust/bad/BUILD": "cargo test\n"})
	for vname, validate := range validators(packages) {
		if err := validate(gitexec.Git{}, root); !errors.Is(err, gitexec.ErrNoProgram) {
			t.Errorf("%s with the zero Git = %v, want ErrNoProgram", vname, err)
		}
	}
}
