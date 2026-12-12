//go:build linux

package storageleveldbtablelinuxdirectory

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"testing"

	storageleveldbdurabletablewrite "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write"
	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
)

func TestCanonicalTableCreatesAndWritesThroughDurableWriter(t *testing.T) {
	base := t.TempDir()
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	cursor, err := storageleveldbfilenumberreservation.NewLive(1, nil)
	if err != nil {
		t.Fatal(err)
	}
	data := []byte("opaque assembled table bytes")
	receipt, err := storageleveldbdurabletablewrite.Write(cursor, data, storageleveldbdurabletablewrite.Limits{MaxTableBytes: 128}, adapter)
	if err != nil {
		t.Fatal(err)
	}
	if !receipt.Ready || receipt.FileNumber != 1 || receipt.FileName != "000001.ldb" {
		t.Fatalf("receipt=%#v", receipt)
	}
	got, err := os.ReadFile(filepath.Join(base, receipt.FileName))
	if err != nil || string(got) != string(data) {
		t.Fatalf("published file=(%q,%v)", got, err)
	}
	info, err := os.Stat(filepath.Join(base, receipt.FileName))
	if err != nil || info.Mode().Perm() != 0o600 {
		t.Fatalf("mode=(%v,%v), want 0600", info, err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestLegacySSTAliasRefusedWithoutEffects(t *testing.T) {
	base := t.TempDir()
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"000001.sst", "1.ldb", "000000.ldb", "000001.dbtmp", "../000001.ldb", "0000001.ldb"} {
		file, err := adapter.CreateExclusive(name)
		if file != nil || err != ErrInvalidName {
			t.Fatalf("CreateExclusive(%q)=(%v,%v), want invalid name/no handle", name, file, err)
		}
	}
	entries, err := os.ReadDir(base)
	if err != nil || len(entries) != 0 {
		t.Fatalf("invalid names had effects: entries=%v err=%v", entries, err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestNameValidationPrecedesClosedCheck(t *testing.T) {
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if file, err := adapter.CreateExclusive("000001.sst"); file != nil || err != ErrInvalidName {
		t.Fatalf("invalid name after close=(%v,%v), want invalid-name precedence", file, err)
	}
	if file, err := adapter.CreateExclusive("000001.ldb"); file != nil || !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("valid name after close=(%v,%v), want closed", file, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenNilAndClosedRootRefusals(t *testing.T) {
	if adapter, err := Open(nil); adapter != nil || err != ErrNilRoot {
		t.Fatalf("Open(nil)=(%v,%v), want ErrNilRoot", adapter, err)
	}
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if adapter, err := Open(root); adapter != nil || !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("Open(closed root)=(%v,%v), want closed", adapter, err)
	}
}

func TestNilAndClosedAdapterCalls(t *testing.T) {
	var nilAdapter *Adapter
	if err := nilAdapter.Sync(); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("nil Sync=%v", err)
	}
	if file, err := nilAdapter.CreateExclusive("000001.ldb"); file != nil || !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("nil CreateExclusive=(%v,%v)", file, err)
	}
	if err := nilAdapter.Close(); err != nil {
		t.Fatalf("nil Close=%v", err)
	}
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatalf("repeat Close=%v", err)
	}
	if err := adapter.Sync(); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed Sync=%v", err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestExclusiveCollisionPreservesExactPathErrorAndExistingBytes(t *testing.T) {
	base := t.TempDir()
	name := "000009.ldb"
	path := filepath.Join(base, name)
	if err := os.WriteFile(path, []byte("keep"), 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	file, err := adapter.CreateExclusive(name)
	if file != nil || !errors.Is(err, fs.ErrExist) {
		t.Fatalf("CreateExclusive=(%v,%v), want EEXIST/no handle", file, err)
	}
	var pathErr *os.PathError
	if !errors.As(err, &pathErr) || pathErr.Path != name {
		t.Fatalf("error=%#v, want original PathError path %q", err, name)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	got, err := os.ReadFile(path)
	if err != nil || string(got) != "keep" {
		t.Fatalf("existing inode content=(%q,%v)", got, err)
	}
}

func TestRetainedIdentitySurvivesRootCloseAndRename(t *testing.T) {
	parent := t.TempDir()
	original := filepath.Join(parent, "original")
	moved := filepath.Join(parent, "moved")
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(original)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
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
	file, err := adapter.CreateExclusive("000002.ldb")
	if err != nil {
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	if err := adapter.Sync(); err != nil {
		t.Fatal(err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(moved, "000002.ldb")); err != nil {
		t.Fatalf("moved directory lacks file: %v", err)
	}
	if _, err := os.Stat(filepath.Join(original, "000002.ldb")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("replacement directory received file: %v", err)
	}
}

func FuzzCanonicalTable(f *testing.F) {
	for _, seed := range []string{"000001.ldb", "1.ldb", "000001.sst", "000000.ldb", "MANIFEST-000001", "../000001.ldb"} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, name string) {
		if canonicalTable(name) && (len(name) < 10 || name[len(name)-4:] != ".ldb") {
			t.Fatalf("accepted noncanonical table name %q", name)
		}
	})
}
