//go:build unix

package discovery

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
	"time"
)

// hostileBuildFiles are the BUILD files that must never be opened and read.
var hostileBuildFiles = map[string]func(path string) error{
	"fifo":             func(path string) error { return syscall.Mkfifo(path, 0o644) },
	"link to dev zero": func(path string) error { return os.Symlink("/dev/zero", path) },
	"dangling link":    func(path string) error { return os.Symlink("nowhere", path) },
	"too large": func(path string) error {
		return os.WriteFile(path, []byte(strings.Repeat("#", MaxBuildFileBytes+1)), 0o644)
	},
}

// Discovery fails, naming the file, whichever front is the hostile one: the
// selected BUILD, or another platform's beside an ordinary one.
func TestDiscoveryRefusesHostileBuildFiles(t *testing.T) {
	for kind, create := range hostileBuildFiles {
		for _, front := range []string{"BUILD", "BUILD_windows"} {
			t.Run(kind+"/"+front, func(t *testing.T) {
				root := t.TempDir()
				dir := filepath.Join(root, "packages", "python", "demo")
				if err := os.MkdirAll(dir, 0o755); err != nil {
					t.Fatal(err)
				}
				if front != "BUILD" {
					if err := os.WriteFile(filepath.Join(dir, "BUILD"), []byte("echo ok\n"), 0o644); err != nil {
						t.Fatal(err)
					}
				}
				if err := create(filepath.Join(dir, front)); err != nil {
					t.Fatal(err)
				}
				for name, discover := range map[string]func(string) ([]Package, error){
					"host": DiscoverPackages, "all platforms": DiscoverPackagesAllPlatforms,
				} {
					done := discoverAsync(discover, root)
					select {
					case err := <-done:
						var pathErr *os.PathError
						if !errors.As(err, &pathErr) || pathErr.Path != filepath.Join(dir, front) {
							t.Fatalf("%s: got %v; want a refusal naming %s", name, err, front)
						}
					case <-time.After(20 * time.Second):
						t.Fatalf("%s: discovery hung", name)
					}
				}
			})
		}
	}
}

func discoverAsync(discover func(string) ([]Package, error), root string) <-chan error {
	done := make(chan error, 1)
	go func() {
		_, err := discover(root)
		done <- err
	}()
	return done
}

// A directory is not a BUILD file, nor is a link to one: a case-insensitive
// file system answers to BUILD with `build/`.
func TestDirectoriesNamedLikeBuildAreNotBuildFiles(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "packages", "python", "demo")
	if err := os.MkdirAll(filepath.Join(dir, "BUILD_windows"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("BUILD_windows", filepath.Join(dir, "BUILD_mac")); err != nil {
		t.Fatal(err)
	}
	if err := CheckBuildFiles(dir); err != nil {
		t.Fatal(err)
	}
	if fileExists(filepath.Join(dir, "BUILD_windows")) || fileExists(filepath.Join(dir, "BUILD_mac")) {
		t.Fatal("a directory, or a link to one, was taken for a BUILD file")
	}
}
