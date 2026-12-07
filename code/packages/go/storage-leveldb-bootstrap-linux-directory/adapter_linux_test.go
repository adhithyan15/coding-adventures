//go:build linux

package storageleveldbbootstraplinuxdirectory

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"sync"
	"testing"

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
