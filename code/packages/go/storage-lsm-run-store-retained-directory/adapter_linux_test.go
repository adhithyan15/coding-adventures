//go:build linux

package storagelsmrunstoreretaindirectory

import (
	"bytes"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"syscall"
	"testing"

	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	orderedrun "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run"
	storagelsmrunstore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-store"
)

func TestCreatedCollisionExtentAndExactRemoval(t *testing.T) {
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	_ = root.Close()
	if err != nil {
		t.Fatal(err)
	}
	defer directory.Close()
	backend, err := New(directory, 0x1234)
	if err != nil {
		t.Fatal(err)
	}
	const id storagelsmrunstore.ID = 7
	name := formatName(0x1234, uint64(id))
	file, outcome, err := backend.CreateExclusive(id)
	if err != nil || outcome != storagelsmrunstore.CreateCreated || file == nil {
		t.Fatalf("CreateExclusive() = (%T, %v, %v)", file, outcome, err)
	}
	if _, err := file.Write([]byte("first-run")); err != nil {
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(filepath.Join(path, name))
	if err != nil {
		t.Fatal(err)
	}
	if got := info.Mode().Perm(); got != 0o600 {
		t.Fatalf("created mode=%#o, want 0600", got)
	}
	collision, outcome, err := backend.CreateExclusive(id)
	if collision != nil || outcome != storagelsmrunstore.CreateNoEffect || !errors.Is(err, fs.ErrExist) {
		t.Fatalf("collision = (%v, %v, %v), want no-effect EEXIST", collision, outcome, err)
	}
	reader, size, err := backend.Open(id)
	if err != nil {
		t.Fatal(err)
	}
	if size != int64(len("first-run")) {
		t.Fatalf("Open size=%d", size)
	}
	data := make([]byte, size)
	if _, err := reader.ReadAt(data, 0); err != nil && !errors.Is(err, io.EOF) {
		t.Fatal(err)
	}
	if string(data) != "first-run" {
		t.Fatalf("read data=%q", data)
	}
	if err := reader.Close(); err != nil {
		t.Fatal(err)
	}
	if err := backend.Remove(id); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(path, name)); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("removed name stat error=%v", err)
	}
	if _, _, err := backend.Open(id); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("Open removed ID error=%v", err)
	}
}

func TestRetainedDirectoryRenameAndDecoyPath(t *testing.T) {
	base := t.TempDir()
	original := filepath.Join(base, "db")
	moved := filepath.Join(base, "moved")
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(original)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	_ = root.Close()
	if err != nil {
		t.Fatal(err)
	}
	defer directory.Close()
	backend, err := New(directory, 0xfedcba9876543210)
	if err != nil {
		t.Fatal(err)
	}
	const id storagelsmrunstore.ID = 0x1122334455667788
	name := formatName(0xfedcba9876543210, uint64(id))
	if err := os.Rename(original, moved); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(original, name), []byte("decoy"), 0o600); err != nil {
		t.Fatal(err)
	}
	file, outcome, err := backend.CreateExclusive(id)
	if err != nil || outcome != storagelsmrunstore.CreateCreated {
		t.Fatalf("retained CreateExclusive() = (%v, %v)", outcome, err)
	}
	if _, err := file.Write([]byte("retained-object")); err != nil {
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	reader, size, err := backend.Open(id)
	if err != nil || size != int64(len("retained-object")) {
		t.Fatalf("retained Open() size=%d error=%v", size, err)
	}
	data := make([]byte, size)
	if _, err := reader.ReadAt(data, 0); err != nil && !errors.Is(err, io.EOF) {
		t.Fatal(err)
	}
	if string(data) != "retained-object" {
		t.Fatalf("retained data=%q", data)
	}
	if err := reader.Close(); err != nil {
		t.Fatal(err)
	}
	if err := backend.Remove(id); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(moved, name)); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("removed retained name stat error=%v", err)
	}
	if got, err := os.ReadFile(filepath.Join(original, name)); err != nil || !bytes.Equal(got, []byte("decoy")) {
		t.Fatalf("decoy after retained removal = %q, %v", got, err)
	}
}

func TestInvalidIDsAndNamespaceDoNotTouchDirectory(t *testing.T) {
	if _, err := New(nil, 1); !errors.Is(err, ErrNilDirectory) {
		t.Fatalf("New(nil)=%v", err)
	}
	temp := t.TempDir()
	root, err := os.OpenRoot(temp)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	_ = root.Close()
	if err != nil {
		t.Fatal(err)
	}
	defer directory.Close()
	if _, err := New(directory, 0); !errors.Is(err, ErrZeroNamespace) {
		t.Fatalf("New zero token=%v", err)
	}
	backend, err := New(directory, 1)
	if err != nil {
		t.Fatal(err)
	}
	if file, outcome, err := backend.CreateExclusive(0); file != nil || outcome != storagelsmrunstore.CreateNoEffect || !errors.Is(err, ErrInvalidRunID) {
		t.Fatalf("Create zero ID = (%v, %v, %v)", file, outcome, err)
	}
	if _, _, err := backend.Open(0); !errors.Is(err, ErrInvalidRunID) {
		t.Fatalf("Open zero ID=%v", err)
	}
	if err := backend.Remove(0); !errors.Is(err, ErrInvalidRunID) {
		t.Fatalf("Remove zero ID=%v", err)
	}
	entries, err := os.ReadDir(temp)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 0 {
		t.Fatalf("invalid input created entries: %v", entries)
	}
}

func TestOpenAndRemoveRefuseFinalSymlinkWithoutFollowingIt(t *testing.T) {
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	_ = root.Close()
	if err != nil {
		t.Fatal(err)
	}
	defer directory.Close()
	backend, err := New(directory, 0x21)
	if err != nil {
		t.Fatal(err)
	}
	name := formatName(0x21, 1)
	target := filepath.Join(t.TempDir(), "outside")
	if err := os.WriteFile(target, []byte("must remain"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, filepath.Join(path, name)); err != nil {
		t.Fatal(err)
	}
	if file, size, err := backend.Open(1); file != nil || size != 0 || err != syscall.ELOOP {
		t.Fatalf("Open symlink=(%v,%d,%v), want raw ELOOP", file, size, err)
	}
	if err := backend.Remove(1); err != storageleveldbretaineddirectory.ErrNotRegular {
		t.Fatalf("Remove symlink=%v, want exact ErrNotRegular", err)
	}
	if got, err := os.ReadFile(target); err != nil || string(got) != "must remain" {
		t.Fatalf("symlink target after refusal=%q, %v", got, err)
	}
}

func TestRemovedRetainedDirectoryCreateIsUnknownAndNotRemovable(t *testing.T) {
	base := t.TempDir()
	path := filepath.Join(base, "db")
	if err := os.Mkdir(path, 0o700); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	_ = root.Close()
	if err != nil {
		t.Fatal(err)
	}
	defer directory.Close()
	backend, err := New(directory, 0x77)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(path, 0o700); err != nil {
		t.Fatal(err)
	}
	foreign := filepath.Join(path, formatName(0x77, 1))
	if err := os.WriteFile(foreign, []byte("foreign entry"), 0o600); err != nil {
		t.Fatal(err)
	}
	store, err := storagelsmrunstore.New(backend, storagelsmrunstore.Limits{
		Run:         orderedrun.Limits{MaxRunBytes: 4096, MaxEntries: 8, MaxKeyBytes: 128, MaxValueBytes: 256},
		MaxAttempts: 2, MaxRuns: 2, MaxOpenReaders: 1, MaxRetainedBytes: 8192,
	})
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, createErr := store.Begin()
	if writer != nil || attempt.ID != 1 || attempt.Outcome != storagelsmrunstore.CreateUnknown || !errors.Is(createErr, fs.ErrNotExist) {
		t.Fatalf("Begin on removed held directory=(%v,%+v,%v), want unknown ENOENT", writer, attempt, createErr)
	}
	if err := store.Remove(attempt.ID); err != storagelsmrunstore.ErrNotOwned {
		t.Fatalf("Remove unknown ID=%v, want ErrNotOwned", err)
	}
	if got, err := os.ReadFile(foreign); err != nil || string(got) != "foreign entry" {
		t.Fatalf("replacement-path entry after non-owned remove=%q, %v", got, err)
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
}
