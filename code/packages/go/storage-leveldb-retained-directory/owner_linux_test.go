//go:build linux

package storageleveldbretaineddirectory

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func FuzzValidBasename(f *testing.F) {
	for _, seed := range []string{"", ".", "..", "ordinary.name", "nested/name", `back\\slash`, "nul\x00name", "unicode-λ"} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, name string) {
		if validBasename(name) && (name == "" || name == "." || name == ".." ||
			strings.ContainsAny(name, "/\\\x00")) {
			t.Fatalf("accepted unsafe basename %q", name)
		}
	})
}

func TestCoreAcceptsPolicyAgnosticNamesAndRejectsPathComponents(t *testing.T) {
	base := t.TempDir()
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}

	for _, name := range []string{"arbitrary.name", "not-a-LevelDB-name", ".hidden"} {
		file, err := directory.CreateExclusive(name, 0o600)
		if err != nil {
			t.Fatalf("core rejected policy-agnostic basename %q: %v", name, err)
		}
		if err := file.Close(); err != nil {
			t.Fatal(err)
		}
	}
	for _, name := range []string{"", ".", "..", "../escape", "a/b", `a\b`, "bad\x00name"} {
		if file, err := directory.CreateExclusive(name, 0o600); file != nil || err != ErrInvalidBasename {
			t.Fatalf("CreateExclusive(%q)=(%v,%v), want no handle and invalid basename", name, file, err)
		}
	}
	if err := directory.Sync(); err != nil {
		t.Fatal(err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"arbitrary.name", "not-a-LevelDB-name", ".hidden"} {
		if info, err := os.Stat(filepath.Join(base, name)); err != nil || !info.Mode().IsRegular() {
			t.Fatalf("admitted basename %q stat=(%v,%v)", name, info, err)
		}
	}
}

func TestCoreRetainsDirectoryIdentityAndDoesNotFollowCollidingSymlink(t *testing.T) {
	parent := t.TempDir()
	original := filepath.Join(parent, "original")
	moved := filepath.Join(parent, "moved")
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	target := filepath.Join(parent, "target")
	if err := os.WriteFile(target, []byte("keep"), 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(original)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(original, moved); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, filepath.Join(moved, "existing")); err != nil {
		t.Fatal(err)
	}
	if file, err := directory.CreateExclusive("existing", 0o600); file != nil || !errors.Is(err, fs.ErrExist) {
		t.Fatalf("symlink collision=(%v,%v), want EEXIST and no handle", file, err)
	}
	file, err := directory.CreateExclusive("new-entry", 0o600)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := file.Write([]byte("original identity")); err != nil {
		t.Fatal(err)
	}
	if err := file.Sync(); err != nil {
		t.Fatal(err)
	}
	if err := directory.Sync(); err != nil {
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
	if got, err := os.ReadFile(filepath.Join(moved, "new-entry")); err != nil || string(got) != "original identity" {
		t.Fatalf("retained destination=(%q,%v)", got, err)
	}
	if _, err := os.Stat(filepath.Join(original, "new-entry")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("replacement directory received entry: %v", err)
	}
	if got, err := os.ReadFile(target); err != nil || string(got) != "keep" {
		t.Fatalf("symlink target changed=(%q,%v)", got, err)
	}
}

func TestCoreNilAndClosedCalls(t *testing.T) {
	if directory, err := Open(nil); directory != nil || err != ErrNilRoot {
		t.Fatalf("Open(nil)=(%v,%v)", directory, err)
	}
	var nilDirectory *Directory
	if file, err := nilDirectory.CreateExclusive("x", 0o600); file != nil || !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("nil CreateExclusive=(%v,%v)", file, err)
	}
	if err := nilDirectory.Sync(); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("nil Sync=%v", err)
	}
	if err := nilDirectory.Close(); err != nil {
		t.Fatalf("nil Close=%v", err)
	}
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
	if file, err := directory.CreateExclusive("x", 0o600); file != nil || !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed CreateExclusive=(%v,%v)", file, err)
	}
	if err := directory.Sync(); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed Sync=%v", err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}
