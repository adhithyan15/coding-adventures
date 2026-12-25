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
