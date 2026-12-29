package buildfile

import (
	"os"
	"path/filepath"
	"runtime"
	"testing"
)

func write(t *testing.T, path, content string) {
	t.Helper()
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

func link(t *testing.T, target, path string) {
	t.Helper()
	if err := os.Symlink(target, path); err != nil {
		t.Skipf("cannot create a symlink here: %v", err)
	}
}

func holds(t *testing.T, path, want string) {
	t.Helper()
	got, err := os.ReadFile(path)
	if err != nil || string(got) != want {
		t.Errorf("%s: got %q, %v; want %q", path, got, err, want)
	}
}

// only fails if the directory holds anything else, such as a temporary file.
func only(t *testing.T, directory string, names int) {
	t.Helper()
	entries, err := os.ReadDir(directory)
	if err != nil || len(entries) != names {
		t.Errorf("want %d entries, got %v, %v", names, entries, err)
	}
}

func TestWriteCreatesAndReplaces(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "file")
	for _, content := range []string{"first", "second"} {
		if err := Write(root, "file", []byte(content), 0o640); err != nil {
			t.Fatal(err)
		}
		holds(t, path, content)
		only(t, root, 1)
		if info, err := os.Stat(path); runtime.GOOS != "windows" && (err != nil || info.Mode().Perm() != 0o640) {
			t.Errorf("mode: %v, %v", info.Mode(), err)
		}
	}
}

func TestWriteNeverFollowsALink(t *testing.T) {
	outside := filepath.Join(t.TempDir(), "outside")
	write(t, outside, "untouched")
	root := t.TempDir()

	// The old fixed temporary name is just another file now.
	link(t, outside, filepath.Join(root, "file.tmp"))
	if err := Write(root, "file", []byte("data"), 0o600); err != nil {
		t.Fatal(err)
	}
	holds(t, outside, "untouched")
	holds(t, filepath.Join(root, "file"), "data")

	// A link at the destination, or in a parent, is refused.
	link(t, outside, filepath.Join(root, "linked"))
	link(t, filepath.Dir(outside), filepath.Join(root, "up"))
	if err := os.Mkdir(filepath.Join(root, "directory"), 0o755); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"linked", "up/outside", "directory", "../outside", "absent/file", "file/under-a-file"} {
		if err := Write(root, name, []byte("data"), 0o600); err == nil {
			t.Errorf("%s was written", name)
		}
	}
	holds(t, outside, "untouched")
	only(t, root, 5)
	if err := Write(filepath.Join(root, "absent"), "file", nil, 0o600); err == nil {
		t.Error("an absent root was written to")
	}
}

// What Write relies on: renaming over a link replaces the link, so even one
// that appears after the check is not written through.
func TestRenameReplacesALinkRatherThanFollowingIt(t *testing.T) {
	outside := filepath.Join(t.TempDir(), "outside")
	write(t, outside, "untouched")
	root := t.TempDir()
	write(t, filepath.Join(root, "new"), "data")
	link(t, outside, filepath.Join(root, "destination"))
	opened, err := os.OpenRoot(root)
	if err != nil {
		t.Fatal(err)
	}
	defer opened.Close()
	if err := opened.Rename("new", "destination"); err != nil {
		t.Fatal(err)
	}
	holds(t, outside, "untouched")
	holds(t, filepath.Join(root, "destination"), "data")
	if info, err := os.Lstat(filepath.Join(root, "destination")); err != nil || !info.Mode().IsRegular() {
		t.Errorf("the link is still there: %v, %v", info, err)
	}
}
