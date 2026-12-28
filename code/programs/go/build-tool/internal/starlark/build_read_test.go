//go:build unix

package starlark

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
)

// hostileBuildFiles makes, one per case, a repository whose code/pkg/BUILD
// must not be read.
func hostileBuildFiles(t *testing.T) map[string]string {
	t.Helper()
	outside := filepath.Join(t.TempDir(), "outside")
	if err := os.WriteFile(outside, []byte("_targets = []\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	repositories := map[string]string{}
	for name, make := range map[string]func(string) error{
		"escaping symlink": func(path string) error { return os.Symlink(outside, path) },
		"FIFO":             func(path string) error { return syscall.Mkfifo(path, 0o644) },
		"oversized": func(path string) error {
			return os.WriteFile(path, []byte(strings.Repeat("# x\n", 1<<18+1)), 0o644)
		},
	} {
		repo := t.TempDir()
		dir := filepath.Join(repo, "code", "pkg")
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := make(filepath.Join(dir, "BUILD")); err != nil {
			t.Fatal(err)
		}
		repositories[name] = repo
	}
	return repositories
}

func TestHostileBuildFilesAreNotRead(t *testing.T) {
	for name, repo := range hostileBuildFiles(t) {
		dir := filepath.Join(repo, "code", "pkg")
		_, err := EvaluateBuildFile(filepath.Join(dir, "BUILD"), dir, repo, nil)
		var panicked *PanicError
		if !errors.As(err, &panicked) {
			t.Errorf("%s: got %v, want a PanicError", name, err)
		}
	}
}
