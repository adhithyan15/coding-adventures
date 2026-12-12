//go:build linux

package storageleveldbretaineddirectory

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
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

func TestOpenRegularModesAreNoncreatingAndPositioned(t *testing.T) {
	base := t.TempDir()
	path := filepath.Join(base, "MANIFEST-000001")
	if err := os.WriteFile(path, []byte("original"), 0o640); err != nil {
		t.Fatal(err)
	}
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
	before, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}

	readOnly, err := directory.OpenRegular("MANIFEST-000001", ReadOnly)
	if err != nil {
		t.Fatal(err)
	}
	contents := make([]byte, len("original"))
	if n, err := readOnly.ReadAt(contents, 0); err != nil || n != len(contents) || string(contents) != "original" {
		t.Fatalf("read-only read=(%d,%q,%v)", n, contents, err)
	}
	if n, err := readOnly.WriteAt([]byte("x"), 0); err == nil || n != 0 {
		t.Fatalf("read-only WriteAt=(%d,%v), want failure", n, err)
	}
	if err := readOnly.Close(); err != nil {
		t.Fatal(err)
	}

	readWrite, err := directory.OpenRegular("MANIFEST-000001", ReadWrite)
	if err != nil {
		t.Fatal(err)
	}
	unchanged, err := os.ReadFile(path)
	if err != nil || string(unchanged) != "original" {
		t.Fatalf("open modified file before positioned write=(%q,%v)", unchanged, err)
	}
	if n, err := readWrite.WriteAt([]byte("X"), 2); err != nil || n != 1 {
		t.Fatalf("read-write positioned write=(%d,%v)", n, err)
	}
	if err := readWrite.Close(); err != nil {
		t.Fatal(err)
	}
	after, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if before.Size() != after.Size() || before.Mode().Perm() != after.Mode().Perm() {
		t.Fatalf("open changed file metadata: before=%#v after=%#v", before, after)
	}
	got, err := os.ReadFile(path)
	if err != nil || string(got) != "orXginal" {
		t.Fatalf("positioned result=(%q,%v)", got, err)
	}
	if _, err := os.Stat(filepath.Join(base, "missing")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("OpenRegular created missing entry: %v", err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenRegularRejectsFinalSymlinkFIFOAndDirectory(t *testing.T) {
	base := t.TempDir()
	target := filepath.Join(base, "target")
	if err := os.WriteFile(target, []byte("unchanged"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, filepath.Join(base, "link")); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(base, "directory"), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(base, "fifo"), 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	for name, want := range map[string]error{
		"link":      syscall.ELOOP,
		"fifo":      ErrNotRegular,
		"directory": ErrNotRegular,
	} {
		file, err := directory.OpenRegular(name, ReadOnly)
		if file != nil || !errors.Is(err, want) {
			t.Fatalf("OpenRegular(%q)=(%v,%v), want %v", name, file, err, want)
		}
	}
	if got, err := os.ReadFile(target); err != nil || string(got) != "unchanged" {
		t.Fatalf("symlink target changed=(%q,%v)", got, err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenRegularValidatesModeAndNameBeforeFilesystemAccess(t *testing.T) {
	if file, err := (*Directory)(nil).OpenRegular("bad/name", OpenMode(255)); file != nil || err != ErrInvalidOpenMode {
		t.Fatalf("nil invalid OpenRegular=(%v,%v)", file, err)
	}
	if file, err := (*Directory)(nil).OpenRegular("bad/name", ReadOnly); file != nil || err != ErrInvalidBasename {
		t.Fatalf("nil invalid name OpenRegular=(%v,%v)", file, err)
	}
	for _, name := range []string{"", ".", "..", "nested/path", `back\slash`, "nul\x00name"} {
		if file, err := (*Directory)(nil).OpenRegular(name, ReadOnly); file != nil || err != ErrInvalidBasename {
			t.Fatalf("OpenRegular(%q)=(%v,%v), want invalid basename", name, file, err)
		}
	}
	base := t.TempDir()
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	if file, err := directory.OpenRegular("missing", OpenMode(9)); file != nil || err != ErrInvalidOpenMode {
		t.Fatalf("invalid mode reached filesystem=(%v,%v)", file, err)
	}
	if file, err := directory.OpenRegular("missing", ReadOnly); file != nil || !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("missing OpenRegular=(%v,%v)", file, err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenRegularSurvivesBorrowerCloseAndDirectoryRename(t *testing.T) {
	parent := t.TempDir()
	original := filepath.Join(parent, "original")
	moved := filepath.Join(parent, "moved")
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(original, "MANIFEST-000001"), []byte("held identity"), 0o600); err != nil {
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
	file, err := directory.OpenRegular("MANIFEST-000001", ReadOnly)
	if err != nil {
		t.Fatal(err)
	}
	got, err := io.ReadAll(file)
	if err != nil || string(got) != "held identity" {
		t.Fatalf("opened moved identity=(%q,%v)", got, err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := file.Stat(); err != nil {
		t.Fatalf("caller-owned file closed with directory: %v", err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenRegularRacesCloseWithoutLeakingHandles(t *testing.T) {
	base := t.TempDir()
	if err := os.WriteFile(filepath.Join(base, "manifest"), []byte("contents"), 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	start := make(chan struct{})
	errs := make(chan error, 65)
	var workers sync.WaitGroup
	for range 64 {
		workers.Add(1)
		go func() {
			defer workers.Done()
			<-start
			file, err := directory.OpenRegular("manifest", ReadOnly)
			if err != nil {
				if !errors.Is(err, fs.ErrClosed) {
					errs <- err
				}
				return
			}
			if file == nil {
				errs <- errors.New("successful OpenRegular returned nil file")
				return
			}
			if err := file.Close(); err != nil {
				errs <- err
			}
		}()
	}
	closeDone := make(chan error, 1)
	go func() { <-start; closeDone <- directory.Close() }()
	close(start)
	workers.Wait()
	closeErr := <-closeDone
	close(errs)
	for err := range errs {
		t.Error(err)
	}
	if closeErr != nil {
		t.Fatal(closeErr)
	}
}

func TestUnlinkRegularUsesRetainedIdentityAndExactObservedName(t *testing.T) {
	parent := t.TempDir()
	original := filepath.Join(parent, "original")
	moved := filepath.Join(parent, "moved")
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	for name, contents := range map[string]string{
		"000003.log": "canonical alias",
		"3.log":      "observed alias",
	} {
		if err := os.WriteFile(filepath.Join(original, name), []byte(contents), 0o600); err != nil {
			t.Fatal(err)
		}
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
	if err := os.WriteFile(filepath.Join(original, "3.log"), []byte("decoy"), 0o600); err != nil {
		t.Fatal(err)
	}

	if err := directory.UnlinkRegular("3.log"); err != nil {
		t.Fatal(err)
	}
	if err := directory.Sync(); err != nil {
		t.Fatalf("explicit retained Sync: %v", err)
	}
	if _, err := os.Lstat(filepath.Join(moved, "3.log")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("observed spelling survived retained unlink: %v", err)
	}
	if got, err := os.ReadFile(filepath.Join(moved, "000003.log")); err != nil || string(got) != "canonical alias" {
		t.Fatalf("different alias changed=(%q,%v)", got, err)
	}
	if got, err := os.ReadFile(filepath.Join(original, "3.log")); err != nil || string(got) != "decoy" {
		t.Fatalf("decoy path changed=(%q,%v)", got, err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestUnlinkRegularRejectsSymlinkFIFOAndDirectory(t *testing.T) {
	base := t.TempDir()
	target := filepath.Join(base, "target")
	if err := os.WriteFile(target, []byte("unchanged"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, filepath.Join(base, "link")); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(filepath.Join(base, "missing-target"), filepath.Join(base, "dangling")); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(base, "directory"), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(base, "fifo"), 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	for _, name := range []string{"link", "dangling", "fifo", "directory"} {
		if err := directory.UnlinkRegular(name); err != ErrNotRegular {
			t.Fatalf("UnlinkRegular(%q)=%v, want ErrNotRegular", name, err)
		}
		if _, err := os.Lstat(filepath.Join(base, name)); err != nil {
			t.Fatalf("refused entry %q was changed: %v", name, err)
		}
	}
	if got, err := os.ReadFile(target); err != nil || string(got) != "unchanged" {
		t.Fatalf("symlink target changed=(%q,%v)", got, err)
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestUnlinkRegularReturnsRawMissingAndDuplicateErrors(t *testing.T) {
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	for range 2 {
		err := directory.UnlinkRegular("absent.wal")
		if !errors.Is(err, fs.ErrNotExist) {
			t.Fatalf("missing unlink error=%v, want not-exist", err)
		}
		var pathErr *os.PathError
		if !errors.As(err, &pathErr) || pathErr.Op != "statat" {
			t.Fatalf("missing unlink error=%T %v, want raw retained-root Lstat error", err, err)
		}
	}
	if err := directory.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestUnlinkRegularValidatesNameBeforeNilOrClosedState(t *testing.T) {
	for _, name := range []string{"", ".", "..", "../escape", "a/b", `a\\b`, "bad\x00name"} {
		if err := (*Directory)(nil).UnlinkRegular(name); err != ErrInvalidBasename {
			t.Fatalf("nil UnlinkRegular(%q)=%v, want invalid basename", name, err)
		}
	}
	if err := (*Directory)(nil).UnlinkRegular("valid.name"); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("nil UnlinkRegular=%v, want closed", err)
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
	if err := directory.UnlinkRegular("valid.name"); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed UnlinkRegular=%v, want closed", err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestUnlinkRegularRacesClose(t *testing.T) {
	base := t.TempDir()
	if err := os.WriteFile(filepath.Join(base, "entry"), []byte("contents"), 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	start := make(chan struct{})
	errs := make(chan error, 65)
	var workers sync.WaitGroup
	var removed atomic.Int32
	for range 64 {
		workers.Add(1)
		go func() {
			defer workers.Done()
			<-start
			err := directory.UnlinkRegular("entry")
			if err == nil {
				removed.Add(1)
			}
			if err != nil && !errors.Is(err, fs.ErrNotExist) && !errors.Is(err, fs.ErrClosed) {
				errs <- err
			}
		}()
	}
	closeDone := make(chan error, 1)
	go func() { <-start; closeDone <- directory.Close() }()
	close(start)
	workers.Wait()
	closeErr := <-closeDone
	close(errs)
	for err := range errs {
		t.Error(err)
	}
	if closeErr != nil {
		t.Fatal(closeErr)
	}
	_, statErr := os.Lstat(filepath.Join(base, "entry"))
	if removed.Load() == 1 && !errors.Is(statErr, fs.ErrNotExist) {
		t.Fatalf("successful concurrent unlink left entry: %v", statErr)
	}
	if removed.Load() == 0 && statErr != nil {
		t.Fatalf("entry disappeared without an unlink result: %v", statErr)
	}
}
