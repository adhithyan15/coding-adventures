package main

// The location check as the program runs it: a real git repository, and an
// ADJ package in a directory discovery skips. Before the check existed this
// run planned one package and exited 0.

import (
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/adjpkg"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func TestRunRefusesAdjManifestUnderSkippedDirectory(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"code/packages/python/ok/BUILD":                   "echo ok\n",
		"code/specs/data/hidden/adj-package.json":         "{}\n",
		"code/packages/python/ok/target/adj-package.json": "{}\n",
		".gitignore": "target/\n",
	} {
		path := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if output, err := exec.Command("git", "init", "-q", root).CombinedOutput(); err != nil {
		t.Fatalf("git init: %v\n%s", err, output)
	}

	// Ignored build output is not listed; the untracked golden tree is.
	listed, err := adjManifestLister(newHostGit(root), root)()
	if err != nil || !slices.Equal(listed, []string{"code/specs/data/hidden/adj-package.json"}) {
		t.Fatalf("listed = %v, %v", listed, err)
	}

	// Build and run the program itself, so that no process-wide flag or
	// argument state is swapped inside the test binary.
	program := filepath.Join(t.TempDir(), "build-tool.exe")
	if output, err := exec.Command("go", "build", "-o", program, ".").CombinedOutput(); err != nil {
		t.Fatalf("go build: %v\n%s", err, output)
	}
	// With BUILD-file validation off: the refusal must not depend on it.
	output, err := exec.Command(program, "-root", root, "-force", "-dry-run", "-validate-build-files=false").CombinedOutput()
	var exit *exec.ExitError
	if !errors.As(err, &exit) || exit.ExitCode() != 2 {
		t.Fatalf("err = %v, want exit 2; output:\n%s", err, output)
	}
	want := adjpkg.UnbuildableCode + ": code/specs/data/hidden/adj-package.json: discovery skips \"specs\" directories"
	if !strings.Contains(string(output), want) {
		t.Fatalf("output lacks %q:\n%s", want, output)
	}
}

// A deps= line can be valid on the host and wrong in another platform's BUILD.
// Only plan emission reads that file, and it must stop with the same exit
// status the spec gives the host's refusal.
func TestPlanRefusesBadAdjDepsInAnotherPlatformsBuild(t *testing.T) {
	root := t.TempDir()
	const good = "# build-tool: deps=rust/adj-lang-cli\necho ok\n"
	for name, content := range map[string]string{
		"code/packages/rust/adj-lang-cli/BUILD":         "echo ok\n",
		"code/packages/adj/facts/a/BUILD":               good,
		"code/packages/adj/facts/a/BUILD_windows":       "echo ok\n",
		"code/packages/adj/facts/a/BUILD_mac_and_linux": good,
		"code/packages/adj/facts/a/adj-package.json":    "{}\n",
	} {
		path := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if output, err := exec.Command("git", "init", "-q", root).CombinedOutput(); err != nil {
		t.Fatalf("git init: %v\n%s", err, output)
	}
	program := filepath.Join(t.TempDir(), "build-tool.exe")
	if output, err := exec.Command("go", "build", "-o", program, ".").CombinedOutput(); err != nil {
		t.Fatalf("go build: %v\n%s", err, output)
	}
	// On Windows the host's own resolve refuses first; the status is the same.
	output, err := exec.Command(program, "-root", root, "-force",
		"-emit-plan", filepath.Join(root, "plan.json")).CombinedOutput()
	var exit *exec.ExitError
	if !errors.As(err, &exit) || exit.ExitCode() != 2 {
		t.Fatalf("err = %v, want exit 2; output:\n%s", err, output)
	}
	if !strings.Contains(string(output), "ADJ_DEPENDENCY_INVALID: package=adj/facts/a") {
		t.Fatalf("output lacks the refusal:\n%s", output)
	}

	// The Kiln graph export resolves every platform too. It is called here
	// directly, because the program also demands the real repository's
	// external consumers, which this tree does not have.
	packages, err := discovery.DiscoverPackages(filepath.Join(root, "code"))
	if err != nil {
		t.Fatal(err)
	}
	graphPath := filepath.Join(root, "kiln.json")
	if code := emitKilnLegacyGraph(packages, root, graphPath, false); code != 2 {
		t.Fatalf("emitKilnLegacyGraph = %d, want 2", code)
	}
}
