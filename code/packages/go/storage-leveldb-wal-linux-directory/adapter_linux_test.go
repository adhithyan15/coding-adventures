//go:build linux

package storageleveldbwallinuxdirectory

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"syscall"
	"testing"

	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
	storageleveldbwalrotationplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-rotation-plan"
)

func TestAdapterSatisfiesPreparationAndSyncsHeldDirectory(t *testing.T) {
	directory := t.TempDir()
	root, err := os.OpenRoot(directory)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		_ = root.Close()
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}

	var callback storageleveldbwalprepare.Directory = adapter
	cursor, err := storageleveldbfilenumberreservation.NewLive(4, []uint64{3})
	if err != nil {
		t.Fatal(err)
	}
	prepared, err := storageleveldbwalprepare.Prepare(storageleveldbwalrotationplan.State{ActiveWAL: 3, LastSequence: 1}, cursor, callback)
	if err != nil {
		t.Fatal(err)
	}
	if prepared.Receipt.WALName != "000004.log" || !prepared.Receipt.Ready || prepared.Receipt.LastAcknowledged != storageleveldbwalprepare.StageDirectorySynced {
		t.Fatalf("receipt = %#v", prepared.Receipt)
	}
	file, ok := prepared.File.(*os.File)
	if !ok {
		t.Fatalf("dynamic file type = %T, want *os.File", prepared.File)
	}
	if info, err := os.Stat(filepath.Join(directory, "000004.log")); err != nil || !info.Mode().IsRegular() || info.Mode().Perm() != 0o600 {
		t.Fatalf("created WAL stat = (%v,%v)", info, err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCreateExclusiveReturnsExactEEXISTPathErrorAndNilInterface(t *testing.T) {
	directory := t.TempDir()
	if err := os.WriteFile(filepath.Join(directory, "000004.log"), []byte("keep"), 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(directory)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	file, err := adapter.CreateExclusive("000004.log")
	if file != nil || !errors.Is(err, fs.ErrExist) {
		t.Fatalf("CreateExclusive() = (%T,%v), want literal nil and EEXIST", file, err)
	}
	var pathErr *os.PathError
	if !errors.As(err, &pathErr) || pathErr.Op != "openat" || pathErr.Path != "000004.log" {
		t.Fatalf("error = %#v, want original os.PathError", err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(filepath.Join(directory, "000004.log"))
	if err != nil || string(data) != "keep" {
		t.Fatalf("existing file changed: data=%q err=%v", data, err)
	}
}

func TestInvalidAndNoncanonicalNamesHaveNoEffects(t *testing.T) {
	directory := t.TempDir()
	root, err := os.OpenRoot(directory)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{
		"../outside.log", "/000004.log", "000000.log", "0000004.log", "000004.sst", "MANIFEST-000004", "000004.log/",
	} {
		file, err := adapter.CreateExclusive(name)
		if file != nil || !errors.Is(err, ErrInvalidName) {
			t.Errorf("CreateExclusive(%q) = (%T,%v)", name, file, err)
		}
	}
	entries, err := os.ReadDir(directory)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 0 {
		t.Fatalf("invalid names created entries: %v", entries)
	}
	_ = adapter.Close()
	_ = root.Close()
}

func TestSymlinkAndDirectoryNameCollisionsAreNotFollowed(t *testing.T) {
	directory := t.TempDir()
	target := filepath.Join(directory, "target")
	if err := os.WriteFile(target, []byte("unchanged"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, filepath.Join(directory, "000004.log")); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(directory, "000005.log"), 0o700); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(directory)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"000004.log", "000005.log"} {
		file, err := adapter.CreateExclusive(name)
		if file != nil || !errors.Is(err, fs.ErrExist) {
			t.Errorf("CreateExclusive(%q) = (%T,%v)", name, file, err)
		}
	}
	data, err := os.ReadFile(target)
	if err != nil || string(data) != "unchanged" {
		t.Fatalf("symlink target changed: %q %v", data, err)
	}
	_ = adapter.Close()
	_ = root.Close()
}

func TestRetainedDirectoryIdentitySurvivesBorrowerCloseAndRename(t *testing.T) {
	parent := t.TempDir()
	original := filepath.Join(parent, "database")
	moved := filepath.Join(parent, "renamed-database")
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
	file, err := adapter.CreateExclusive("000008.log")
	if err != nil {
		t.Fatal(err)
	}
	osFile, ok := file.(*os.File)
	if !ok {
		t.Fatalf("dynamic file type = %T", file)
	}
	if err := osFile.Sync(); err != nil {
		t.Fatal(err)
	}
	if err := adapter.Sync(); err != nil {
		t.Fatal(err)
	}
	if err := osFile.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(moved, "000008.log")); err != nil {
		t.Fatalf("held directory missing WAL: %v", err)
	}
	if _, err := os.Stat(filepath.Join(original, "000008.log")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("replacement directory received WAL: %v", err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCloseFencesFurtherDirectoryCallsAndIsIdempotent(t *testing.T) {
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
		t.Fatal(err)
	}
	if _, err := adapter.CreateExclusive("000004.log"); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("CreateExclusive after close error = %v", err)
	}
	if err := adapter.Sync(); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("Sync after close error = %v", err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCanonicalNamePredicateMatchesCodecRoundTrip(t *testing.T) {
	for _, test := range []struct {
		name string
		want bool
	}{
		{name: "000004.log", want: true},
		{name: "999999999999999999.log", want: true},
		{name: "000000.log"},
		{name: "4.log"},
		{name: "000004.sst"},
		{name: "MANIFEST-000004"},
		{name: "../000004.log"},
	} {
		if got := canonicalWAL(test.name); got != test.want {
			t.Errorf("canonicalWAL(%q) = %t, want %t", test.name, got, test.want)
		}
	}
}

func TestNilAndClosedHandlesAreRefused(t *testing.T) {
	var nilAdapter *Adapter
	if err := nilAdapter.Sync(); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("nil Adapter.Sync() = %v", err)
	}
	if file, err := nilAdapter.CreateExclusive("000004.log"); file != nil || !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("nil Adapter.CreateExclusive() = (%T,%v)", file, err)
	}
	if err := nilAdapter.Close(); err != nil {
		t.Fatalf("nil Adapter.Close() = %v", err)
	}
	if _, err := Open(nil); !errors.Is(err, ErrNilRoot) {
		t.Fatalf("Open(nil) = %v", err)
	}

	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if adapter != nil || !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("Open(closed root) = (%v,%v)", adapter, err)
	}
}

func TestConcurrentExclusiveCreateHasSingleWinner(t *testing.T) {
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	const contenders = 24
	results := make(chan error, contenders)
	files := make(chan storageleveldbwalprepare.File, contenders)
	start := make(chan struct{})
	for i := 0; i < contenders; i++ {
		go func() {
			<-start
			file, createErr := adapter.CreateExclusive("000004.log")
			if file != nil {
				files <- file
			}
			results <- createErr
		}()
	}
	close(start)
	var winners, collisions int
	for i := 0; i < contenders; i++ {
		err := <-results
		switch {
		case err == nil:
			winners++
		case errors.Is(err, fs.ErrExist):
			collisions++
		default:
			t.Fatalf("create error = %v", err)
		}
	}
	if winners != 1 || collisions != contenders-1 {
		t.Fatalf("winners=%d collisions=%d", winners, collisions)
	}
	if len(files) != 1 {
		t.Fatalf("received %d successful handles", len(files))
	}
	if err := (<-files).Close(); err != nil {
		t.Fatal(err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRemoveWALPreservesObservedAliasAndRetainedIdentity(t *testing.T) {
	parent := t.TempDir()
	original := filepath.Join(parent, "original")
	moved := filepath.Join(parent, "moved")
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	for name, contents := range map[string]string{
		"000003.log": "canonical alias",
		"3.log":      "observed alias",
		"000008.log": "higher wal",
	} {
		if err := os.WriteFile(filepath.Join(original, name), []byte(contents), 0o600); err != nil {
			t.Fatal(err)
		}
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
	if err := os.WriteFile(filepath.Join(original, "3.log"), []byte("decoy"), 0o600); err != nil {
		t.Fatal(err)
	}

	if err := adapter.RemoveWAL("3.log"); err != nil {
		t.Fatalf("RemoveWAL alias: %v", err)
	}
	if err := adapter.RemoveWAL("3.log"); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("repeated RemoveWAL error=%v, want not-exist", err)
	}
	if err := adapter.Sync(); err != nil {
		t.Fatalf("explicit directory Sync: %v", err)
	}
	if _, err := os.Lstat(filepath.Join(moved, "3.log")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("observed alias survived unlink: %v", err)
	}
	for name, want := range map[string]string{
		"000003.log": "canonical alias",
		"000008.log": "higher wal",
	} {
		got, err := os.ReadFile(filepath.Join(moved, name))
		if err != nil || string(got) != want {
			t.Fatalf("retained %s=(%q,%v), want %q", name, got, err, want)
		}
	}
	if got, err := os.ReadFile(filepath.Join(original, "3.log")); err != nil || string(got) != "decoy" {
		t.Fatalf("replacement decoy=(%q,%v)", got, err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRemoveObservedWALAcceptsZeroAndAliasesAcrossRename(t *testing.T) {
	parent := t.TempDir()
	original := filepath.Join(parent, "original")
	moved := filepath.Join(parent, "moved")
	if err := os.Mkdir(original, 0o700); err != nil {
		t.Fatal(err)
	}
	zeroAlias := "000000000000000000000.log"
	positiveAlias := "000000000000000000003.log"
	for _, name := range []string{zeroAlias, positiveAlias} {
		if err := os.WriteFile(filepath.Join(original, name), []byte(name), 0o600); err != nil {
			t.Fatal(err)
		}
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
	for _, name := range []string{zeroAlias, positiveAlias} {
		if err := os.WriteFile(filepath.Join(original, name), []byte("decoy"), 0o600); err != nil {
			t.Fatal(err)
		}
		if err := adapter.RemoveObservedWAL(name); err != nil {
			t.Fatalf("RemoveObservedWAL(%q): %v", name, err)
		}
	}
	if err := adapter.Sync(); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{zeroAlias, positiveAlias} {
		if _, err := os.Lstat(filepath.Join(moved, name)); !errors.Is(err, fs.ErrNotExist) {
			t.Fatalf("retained identity kept %q: %v", name, err)
		}
		if got, err := os.ReadFile(filepath.Join(original, name)); err != nil || string(got) != "decoy" {
			t.Fatalf("replacement decoy %q=(%q,%v)", name, got, err)
		}
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRemoveObservedWALRejectsNonregularZeroAndWrongNames(t *testing.T) {
	directory := t.TempDir()
	target := filepath.Join(directory, "target")
	if err := os.WriteFile(target, []byte("untouched"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, filepath.Join(directory, "0.log")); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(directory, "000000.log"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(directory, "0000000.log"), 0o700); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(directory)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"0.log", "000000.log", "0000000.log"} {
		if err := adapter.RemoveObservedWAL(name); !errors.Is(err, storageleveldbretaineddirectory.ErrNotRegular) {
			t.Errorf("RemoveObservedWAL(%q)=%v, want ErrNotRegular", name, err)
		}
		if _, err := os.Lstat(filepath.Join(directory, name)); err != nil {
			t.Errorf("refused %q changed: %v", name, err)
		}
	}
	for _, name := range []string{"000004.sst", "18446744073709551616.log", "../0.log", "/0.log", "CURRENT"} {
		if err := adapter.RemoveObservedWAL(name); err != ErrInvalidName {
			t.Errorf("RemoveObservedWAL(%q)=%v, want ErrInvalidName", name, err)
		}
	}
	if got, err := os.ReadFile(target); err != nil || string(got) != "untouched" {
		t.Fatalf("symlink target=(%q,%v)", got, err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRemoveObservedWALValidationAndMissingName(t *testing.T) {
	var nilAdapter *Adapter
	if err := nilAdapter.RemoveObservedWAL("CURRENT"); err != ErrInvalidName {
		t.Fatalf("invalid nil name=%v", err)
	}
	if err := nilAdapter.RemoveObservedWAL("0.log"); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("valid zero nil adapter=%v", err)
	}
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := adapter.RemoveObservedWAL("0.log"); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("missing exact zero=%v", err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := adapter.RemoveObservedWAL("0.log"); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed valid zero=%v", err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRemoveWALRejectsWrongKindsZeroOverflowAndPaths(t *testing.T) {
	directory := t.TempDir()
	for _, name := range []string{
		"000004.sst", "000000.log", "18446744073709551616.log",
	} {
		if err := os.WriteFile(filepath.Join(directory, name), []byte("keep"), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	root, err := os.OpenRoot(directory)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{
		"000004.sst", "000000.log", "18446744073709551616.log", "../000004.log", "/000004.log", "CURRENT", "000004.dbtmp",
	} {
		if err := adapter.RemoveWAL(name); !errors.Is(err, ErrInvalidName) {
			t.Errorf("RemoveWAL(%q)=%v, want invalid name", name, err)
		}
	}
	entries, err := os.ReadDir(directory)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 3 {
		t.Fatalf("invalid names changed namespace: %v", entries)
	}
	for _, entry := range entries {
		if data, err := os.ReadFile(filepath.Join(directory, entry.Name())); err != nil || string(data) != "keep" {
			t.Fatalf("invalid name changed %s=(%q,%v)", entry.Name(), data, err)
		}
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRemoveWALAcceptsMaximumPositiveNumberAndRefusesNonregularNames(t *testing.T) {
	directory := t.TempDir()
	maxName := "18446744073709551615.log"
	if err := os.WriteFile(filepath.Join(directory, maxName), []byte("max"), 0o600); err != nil {
		t.Fatal(err)
	}
	target := filepath.Join(directory, "target")
	if err := os.WriteFile(target, []byte("untouched"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, filepath.Join(directory, "000004.log")); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(filepath.Join(directory, "missing"), filepath.Join(directory, "000005.log")); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(directory, "000006.log"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(directory, "000007.log"), 0o700); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(directory)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := adapter.RemoveWAL(maxName); err != nil {
		t.Fatalf("maximum positive WAL removal: %v", err)
	}
	for _, name := range []string{"000004.log", "000005.log", "000006.log", "000007.log"} {
		if err := adapter.RemoveWAL(name); !errors.Is(err, storageleveldbretaineddirectory.ErrNotRegular) {
			t.Errorf("RemoveWAL(%q)=%v, want lower ErrNotRegular", name, err)
		}
		if _, err := os.Lstat(filepath.Join(directory, name)); err != nil {
			t.Errorf("refused nonregular %s was changed: %v", name, err)
		}
	}
	if data, err := os.ReadFile(target); err != nil || string(data) != "untouched" {
		t.Fatalf("symlink target changed=(%q,%v)", data, err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRemoveWALValidatesBeforeNilAndClosedState(t *testing.T) {
	var nilAdapter *Adapter
	if err := nilAdapter.RemoveWAL("000000.log"); err != ErrInvalidName {
		t.Fatalf("nil invalid RemoveWAL=%v, want invalid name", err)
	}
	if err := nilAdapter.RemoveWAL("000001.log"); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("nil valid RemoveWAL=%v, want closed", err)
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
	if err := adapter.RemoveWAL("000000.log"); err != ErrInvalidName {
		t.Fatalf("closed invalid RemoveWAL=%v, want invalid name", err)
	}
	if err := adapter.RemoveWAL("000001.log"); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed valid RemoveWAL=%v, want closed", err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRemoveWALPreservesLowerMissingError(t *testing.T) {
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	err = adapter.RemoveWAL("000004.log")
	if !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("RemoveWAL missing error=%v, want not-exist", err)
	}
	var pathErr *os.PathError
	if !errors.As(err, &pathErr) || pathErr.Op != "statat" || pathErr.Path != "000004.log" {
		t.Fatalf("lower error=%#v, want retained-directory Lstat PathError", err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}
