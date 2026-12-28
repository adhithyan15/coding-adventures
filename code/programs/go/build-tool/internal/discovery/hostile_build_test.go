//go:build unix

package discovery

import (
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
)

// A BUILD file that leaves the tree, never ends or never starts is an error,
// not an empty package and not a hang.
func TestHostileBuildFilesStopDiscovery(t *testing.T) {
	outside := filepath.Join(t.TempDir(), "outside")
	if err := os.WriteFile(outside, []byte("echo secret\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for name, create := range map[string]func(string) error{
		"escaping symlink": func(path string) error { return os.Symlink(outside, path) },
		"FIFO":             func(path string) error { return syscall.Mkfifo(path, 0o644) },
		"oversized": func(path string) error {
			return os.WriteFile(path, []byte(strings.Repeat("# x\n", 1<<18+1)), 0o644)
		},
	} {
		root := t.TempDir()
		dir := filepath.Join(root, "packages", "go", "bad")
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		if err := create(filepath.Join(dir, "BUILD")); err != nil {
			t.Fatal(err)
		}
		for _, discover := range []func(string) ([]Package, error){DiscoverPackages, DiscoverPackagesAllPlatforms} {
			packages, err := discover(root)
			if err == nil || !strings.Contains(err.Error(), "packages/go/bad/BUILD") {
				t.Errorf("%s: got %+v, %v; want an error naming the file", name, packages, err)
			}
		}
	}
}
