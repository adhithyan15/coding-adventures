package main

// Issue #22197, end to end through run(): the ls-files validators and the
// CI-workflow patch get main's git (newHostGit), not a bare "git" that
// inherits the build tool's environment. An inherited GIT_INDEX_FILE or
// GIT_DIR in the build tool's own environment must not change what they
// see. Each test proves its redirect is live with a plain git first.

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

// fixtureGit runs a plain git (found on PATH, the test's environment plus
// extra) in dir, with auto gc and maintenance off.
func fixtureGit(t *testing.T, dir string, extra []string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", append([]string{
		"-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false",
		"-c", "gc.auto=0", "-c", "maintenance.auto=false",
	}, args...)...)
	cmd.Dir = dir
	cmd.Env = append(os.Environ(), extra...)
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("git %v: %v: %s", args, err, out)
	}
	return string(out)
}

// fixtureRepo writes files into a fresh directory and commits them, with a
// branch "base" at that commit.
func fixtureRepo(t *testing.T, files map[string]string) string {
	t.Helper()
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("git is not installed")
	}
	root := realTemp(t)
	writeFixture(t, root, files)
	fixtureGit(t, root, nil, "init", "-q")
	fixtureGit(t, root, nil, "add", "-A")
	fixtureGit(t, root, nil, "commit", "-qm", "base")
	fixtureGit(t, root, nil, "branch", "base")
	return root
}

func writeFixture(t *testing.T, root string, files map[string]string) {
	t.Helper()
	for rel, body := range files {
		path := filepath.Join(root, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
}

func TestRunValidatorsIgnoreAnInheritedIndex(t *testing.T) {
	const tracked = "code/packages/python/demo/node_modules/dep/index.js"
	root := fixtureRepo(t, map[string]string{
		"code/packages/python/demo/BUILD": "echo hi\n",
		tracked:                           "x\n",
	})
	emptyIndex := filepath.Join(t.TempDir(), "index")
	redirect := []string{"GIT_INDEX_FILE=" + emptyIndex}
	fixtureGit(t, root, redirect, "read-tree", "--empty")
	if out := fixtureGit(t, root, redirect, "ls-files"); out != "" {
		t.Fatalf("negative control: the redirected ls-files still listed %q", out)
	}
	t.Setenv("GIT_INDEX_FILE", emptyIndex)
	code, stderr := runBuildTool(t, "-root", root, "-force", "-dry-run", "-validate-build-files")
	if code == 0 || !strings.Contains(stderr, tracked) {
		t.Fatalf("exit %d with an inherited GIT_INDEX_FILE; want the tracked node_modules file refused:\n%s", code, stderr)
	}
}

// buildToolOutput runs the build tool in a child process (so its standard
// output can be read) and returns everything it printed, whatever its exit
// status: the line this test reads comes before the run's later steps.
func buildToolOutput(t *testing.T, args ...string) string {
	t.Helper()
	encoded, err := json.Marshal(args)
	if err != nil {
		t.Fatal(err)
	}
	cmd := exec.Command(os.Args[0], "-test.run=^TestBuildToolPlanProcessHelper$")
	cmd.Env = append(os.Environ(), planProcessArgsEnv+"="+string(encoded))
	out, _ := cmd.CombinedOutput()
	return string(out)
}

func TestRunCIWorkflowPatchIgnoresAnInheritedRepository(t *testing.T) {
	const ciWorkflow = ".github/workflows/ci.yml"
	files := map[string]string{
		"code/packages/python/demo/BUILD": "echo hi\n",
		ciWorkflow:                        "jobs:\n  build:\n    runs-on: ubuntu-latest\n",
	}
	root := fixtureRepo(t, files)
	decoy := fixtureRepo(t, files)
	writeFixture(t, root, map[string]string{ciWorkflow: "jobs:\n  build:\n    runs-on: ubuntu-24.04\n"})
	fixtureGit(t, root, nil, "commit", "-qam", "a shared ci.yml edit")
	redirect := []string{"GIT_DIR=" + filepath.Join(decoy, ".git"), "GIT_WORK_TREE=" + decoy}
	if out := fixtureGit(t, root, redirect, "diff", "--unified=0", "base...HEAD", "--", ciWorkflow); out != "" {
		t.Fatalf("negative control: the redirected patch = %q", out)
	}
	const shared = "ci.yml changed in shared ways"
	args := []string{"-root", root, "-diff-base", "base", "-dry-run", "-validate-build-files=false"}
	if out := buildToolOutput(t, args...); !strings.Contains(out, shared) {
		t.Fatalf("control: the shared ci.yml edit was not seen:\n%s", out)
	}
	for _, kv := range redirect {
		k, v, _ := strings.Cut(kv, "=")
		t.Setenv(k, v)
	}
	if out := buildToolOutput(t, args...); !strings.Contains(out, shared) {
		t.Fatalf("an inherited GIT_DIR hid the shared ci.yml edit:\n%s", out)
	}
}
