//go:build unix

package buildfile

import (
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
)

// swapping changes the file on disk after the first look at it.
type swapping struct {
	rootTree
	swap func()
}

func (s swapping) Stat(name string) (fs.FileInfo, error) {
	info, err := s.rootTree.Stat(name)
	s.swap()
	return info, err
}

// The real tree: a file replaced between the look and the open is caught, and
// a FIFO put there does not hang the open.
func TestAFileSwappedBeforeTheOpenIsNotRead(t *testing.T) {
	for name, c := range map[string]struct {
		put  func(path string) error
		want string
	}{
		"FIFO":    {func(path string) error { return syscall.Mkfifo(path, 0o644) }, "not a regular file"},
		"nothing": {func(string) error { return nil }, "no such file"},
	} {
		dir := t.TempDir()
		path := filepath.Join(dir, "BUILD")
		if err := os.WriteFile(path, []byte("x"), 0o644); err != nil {
			t.Fatal(err)
		}
		root, err := os.OpenRoot(dir)
		if err != nil {
			t.Fatal(err)
		}
		defer root.Close()
		files := swapping{rootTree{root}, func() {
			if err := os.Remove(path); err != nil {
				t.Fatal(err)
			}
			if err := c.put(path); err != nil {
				t.Fatal(err)
			}
		}}
		if _, err := readFrom(files, "BUILD", 9); err == nil || !strings.Contains(err.Error(), c.want) {
			t.Errorf("%s: got %v, want %q", name, err, c.want)
		}
	}
}
