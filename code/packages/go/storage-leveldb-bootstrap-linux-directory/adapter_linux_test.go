//go:build linux

package storageleveldbbootstraplinuxdirectory

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"sync"
	"testing"

	"golang.org/x/sys/unix"

	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbbootstrappublish "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish"
)

func rootFor(t *testing.T, path string) *os.Root {
	t.Helper()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	return root
}

func TestOpenExistingReturnsIdentityBoundWritableDescriptor(t *testing.T) {
	path := t.TempDir()
	name := storageleveldbbootstrapplan.ManifestName
	originalPath := filepath.Join(path, name)
	if err := os.WriteFile(originalPath, []byte("old"), 0600); err != nil {
		t.Fatal(err)
	}
	root := rootFor(t, path)
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	file, err := adapter.OpenExisting(name)
	if err != nil {
		t.Fatal(err)
	}
	var held unix.Stat_t
	if err := unix.Fstat(int(file.Fd()), &held); err != nil {
		t.Fatal(err)
	}
	var entry unix.Stat_t
	if err := unix.Fstatat(int(adapter.dir.Fd()), name, &entry, unix.AT_SYMLINK_NOFOLLOW); err != nil {
		t.Fatal(err)
	}
	if !sameIdentity(&held, &entry) {
		t.Fatal("returned descriptor does not identify the current directory entry")
	}

	renamed := filepath.Join(path, "retained-original")
	if err := os.Rename(originalPath, renamed); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(originalPath, []byte("new"), 0600); err != nil {
		t.Fatal(err)
	}
	if n, err := file.WriteAt([]byte("held"), 0); err != nil || n != 4 {
		t.Fatalf("WriteAt=(%d,%v)", n, err)
	}
	if err := file.Sync(); err != nil {
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	heldBytes, err := os.ReadFile(renamed)
	if err != nil || string(heldBytes) != "held" {
		t.Fatalf("held object=%q err=%v", heldBytes, err)
	}
	replacement, err := os.ReadFile(originalPath)
	if err != nil || string(replacement) != "new" {
		t.Fatalf("replacement object=%q err=%v", replacement, err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenExistingRefusesSymlinkDirectoryAndFIFO(t *testing.T) {
	cases := []struct {
		name string
		make func(string) error
	}{
		{name: "symlink", make: func(path string) error { return os.Symlink("target", path) }},
		{name: "directory", make: func(path string) error { return os.Mkdir(path, 0700) }},
		{name: "fifo", make: func(path string) error { return unix.Mkfifo(path, 0600) }},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			path := t.TempDir()
			name := filepath.Join(path, storageleveldbbootstrapplan.ManifestName)
			if err := test.make(name); err != nil {
				t.Fatal(err)
			}
			root := rootFor(t, path)
			adapter, err := Open(root)
			if err != nil {
				t.Fatal(err)
			}
			file, err := adapter.OpenExisting(storageleveldbbootstrapplan.ManifestName)
			if file != nil {
				_ = file.Close()
			}
			if err != ErrNotRegular {
				t.Fatalf("OpenExisting error=%v, want ErrNotRegular", err)
			}
			if err := adapter.Close(); err != nil {
				t.Fatal(err)
			}
			if err := root.Close(); err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestOpenExclusiveCreatesOnlyPermittedNames(t *testing.T) {
	path := t.TempDir()
	root := rootFor(t, path)
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	file, err := adapter.OpenExclusive(storageleveldbbootstrapplan.WALName, 0600)
	if err != nil {
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := adapter.OpenExclusive("000007.log", 0600); err != ErrInvalidName {
		t.Fatalf("outside OpenExclusive=%v", err)
	}
	if file, err := adapter.OpenExclusive(storageleveldbbootstrapplan.ManifestName, fs.ModeSetuid|0600); file != nil || err != fs.ErrInvalid {
		t.Fatalf("unsupported OpenExclusive mode=(%v,%v), want nil and fs.ErrInvalid", file, err)
	}
	if _, err := os.Lstat(filepath.Join(path, storageleveldbbootstrapplan.ManifestName)); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("invalid OpenExclusive mode created a file: %v", err)
	}
	if _, err := adapter.OpenExclusive(storageleveldbbootstrapplan.WALName, 0600); !errors.Is(err, os.ErrExist) {
		t.Fatalf("duplicate OpenExclusive=%v", err)
	}
	created, err := adapter.CreateExclusive(storageleveldbbootstrapplan.WALName, 0600)
	pathError, pathErrorOK := err.(*os.PathError)
	if created != nil || !pathErrorOK || !errors.Is(err, os.ErrExist) || pathError.Op == "" {
		t.Fatalf("duplicate CreateExclusive=(%v,%#v), want nil and PathError wrapping EEXIST", created, err)
	}
	if file, err := adapter.CreateExclusive(storageleveldbbootstrapplan.ManifestName, fs.ModeSetuid|0600); file != nil {
		t.Fatalf("unsupported CreateExclusive mode returned a handle: %v", file)
	} else if _, ok := err.(*os.PathError); !ok {
		t.Fatalf("unsupported CreateExclusive mode error=%#v, want PathError", err)
	}
	if _, err := os.Lstat(filepath.Join(path, storageleveldbbootstrapplan.ManifestName)); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("unsupported CreateExclusive mode created a file: %v", err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestSameIdentityDistinguishesActualInodes(t *testing.T) {
	path := t.TempDir()
	leftPath, rightPath := filepath.Join(path, "left"), filepath.Join(path, "right")
	if err := os.WriteFile(leftPath, nil, 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(rightPath, nil, 0600); err != nil {
		t.Fatal(err)
	}
	var left, right unix.Stat_t
	if err := unix.Lstat(leftPath, &left); err != nil {
		t.Fatal(err)
	}
	if err := unix.Lstat(rightPath, &right); err != nil {
		t.Fatal(err)
	}
	if !sameIdentity(&left, &left) {
		t.Fatal("same inode did not compare equal")
	}
	if sameIdentity(&left, &right) {
		t.Fatal("distinct inodes compared equal")
	}
}

func TestCloseFDPreservesFirstLowerErrorAndStillCloses(t *testing.T) {
	fd, err := unix.Open("/dev/null", unix.O_RDONLY|unix.O_CLOEXEC, 0)
	if err != nil {
		t.Fatal(err)
	}
	lower := errors.New("first lower error")
	if got := closeFD(fd, lower); got != lower {
		t.Fatalf("closeFD error=%v, want exact first error", got)
	}
	var stat unix.Stat_t
	if err := unix.Fstat(fd, &stat); err != unix.EBADF {
		t.Fatalf("fd remains open after cleanup: %v", err)
	}
}

func TestPublishAfterBorrowedRootCloseAndDirectoryRename(t *testing.T) {
	parent := t.TempDir()
	oldPath, movedPath := filepath.Join(parent, "old"), filepath.Join(parent, "moved")
	if err := os.Mkdir(oldPath, 0755); err != nil {
		t.Fatal(err)
	}
	root := rootFor(t, oldPath)
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(oldPath, movedPath); err != nil {
		t.Fatal(err)
	}
	receipt, err := storageleveldbbootstrappublish.Publish(adapter, 64, 1024)
	if err != nil || receipt.Stage != storageleveldbbootstrappublish.StageComplete {
		t.Fatalf("Publish=(%+v,%v)", receipt, err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	plan, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	for name, want := range map[string][]byte{plan.CurrentName: plan.Current, plan.ManifestName: plan.Manifest, plan.WALName: plan.WAL} {
		got, err := os.ReadFile(filepath.Join(movedPath, name))
		if err != nil || string(got) != string(want) {
			t.Fatalf("%s=%x err=%v want=%x", name, got, err, want)
		}
	}
	if _, err := os.Lstat(filepath.Join(movedPath, storageleveldbbootstrappublish.CurrentTempName)); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("staging entry remains: %v", err)
	}
}

func TestPublishNoReplaceRefusesExistingSymlink(t *testing.T) {
	path := t.TempDir()
	if err := os.WriteFile(filepath.Join(path, "target"), []byte("original"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("target", filepath.Join(path, "CURRENT")); err != nil {
		t.Fatal(err)
	}
	root := rootFor(t, path)
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	temp, err := adapter.CreateExclusive(storageleveldbbootstrappublish.CurrentTempName, 0600)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := temp.WriteAt([]byte("replacement"), 0); err != nil {
		t.Fatal(err)
	}
	if err := temp.Sync(); err != nil {
		t.Fatal(err)
	}
	if err := temp.Close(); err != nil {
		t.Fatal(err)
	}
	if err := adapter.PublishNoReplace(storageleveldbbootstrappublish.CurrentTempName, "CURRENT"); !errors.Is(err, os.ErrExist) {
		t.Fatalf("rename over symlink error=%v", err)
	}
	info, err := adapter.Lstat("CURRENT")
	if err != nil || info.Mode()&fs.ModeSymlink == 0 {
		t.Fatalf("CURRENT changed: info=%v err=%v", info, err)
	}
	got, err := os.ReadFile(filepath.Join(path, "target"))
	if err != nil || string(got) != "original" {
		t.Fatalf("symlink target=%q err=%v", got, err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestConcurrentAdaptersHaveOnePublisherWinner(t *testing.T) {
	path := t.TempDir()
	firstRoot := rootFor(t, path)
	first, err := Open(firstRoot)
	if err != nil {
		t.Fatal(err)
	}
	if err := firstRoot.Close(); err != nil {
		t.Fatal(err)
	}
	secondRoot := rootFor(t, path)
	second, err := Open(secondRoot)
	if err != nil {
		t.Fatal(err)
	}
	if err := secondRoot.Close(); err != nil {
		t.Fatal(err)
	}
	start := make(chan struct{})
	results := make(chan error, 2)
	var wait sync.WaitGroup
	for _, adapter := range []*Adapter{first, second} {
		wait.Add(1)
		go func(adapter *Adapter) {
			defer wait.Done()
			<-start
			_, err := storageleveldbbootstrappublish.Publish(adapter, 64, 1024)
			results <- err
		}(adapter)
	}
	close(start)
	wait.Wait()
	close(results)
	wins := 0
	for err := range results {
		if err == nil {
			wins++
		}
	}
	if wins != 1 {
		t.Fatalf("successful publishers=%d, want one", wins)
	}
	if err := first.Close(); err != nil {
		t.Fatal(err)
	}
	if err := second.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestAdapterPreservesRawRenameFailureAndScopesNames(t *testing.T) {
	path := t.TempDir()
	root := rootFor(t, path)
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := adapter.PublishNoReplace(storageleveldbbootstrappublish.CurrentTempName, "CURRENT"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("missing source error=%v", err)
	}
	if _, err := adapter.Lstat("../escape"); err != ErrInvalidName {
		t.Fatalf("escape Lstat error=%v", err)
	}
	if _, err := adapter.CreateExclusive("outside", 0600); err != ErrInvalidName {
		t.Fatalf("outside create error=%v", err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatalf("second Close=%v", err)
	}
	if _, err := adapter.Lstat("CURRENT"); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("Lstat after Close=%v", err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestAdapterRefusesNilAndClosedRootsWithoutNamespaceEffects(t *testing.T) {
	if adapter, err := Open(nil); adapter != nil || err != ErrNilRoot {
		t.Fatalf("Open(nil)=(%v,%v)", adapter, err)
	}

	path := t.TempDir()
	closedRoot := rootFor(t, path)
	if err := closedRoot.Close(); err != nil {
		t.Fatal(err)
	}
	if adapter, err := Open(closedRoot); adapter != nil || err == nil {
		t.Fatalf("Open(closed root)=(%v,%v), want refusal", adapter, err)
	}

	root := rootFor(t, path)
	adapter, err := Open(root)
	if err != nil {
		t.Fatal(err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := adapter.Lstat(storageleveldbbootstrapplan.CurrentName); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed Lstat=%v", err)
	}
	if file, err := adapter.CreateExclusive(storageleveldbbootstrappublish.CurrentTempName, 0600); file != nil || !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed CreateExclusive=(%v,%v)", file, err)
	}
	if err := adapter.PublishNoReplace(storageleveldbbootstrappublish.CurrentTempName, storageleveldbbootstrapplan.CurrentName); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed PublishNoReplace=%v", err)
	}
	if err := adapter.Sync(); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed Sync=%v", err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatalf("repeated Close=%v", err)
	}
	entries, err := os.ReadDir(path)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 0 {
		t.Fatalf("closed operations created namespace entries: %+v", entries)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}
