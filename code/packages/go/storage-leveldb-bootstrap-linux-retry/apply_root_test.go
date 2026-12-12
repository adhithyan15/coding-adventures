//go:build linux

package storageleveldbbootstraplinuxretry

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	storageleveldbbootstraplinuxassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-assess"
	storageleveldbbootstraplinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-directory"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	"golang.org/x/sys/unix"
)

func TestApplyRootPublishesWhileHoldingOneDirectoryLease(t *testing.T) {
	path := t.TempDir()
	root := openRoot(t, path)
	receipt, err := ApplyRoot(root, 64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	if !receipt.ReadyForOpen || !receipt.CurrentPublished || !receipt.CurrentMayBeVisible {
		t.Fatalf("unexpected completion receipt: %+v", receipt)
	}
	assessment, err := storageleveldbbootstraplinuxassess.AssessRoot(root, 64, 1024)
	if err != nil || assessment.Projection.String() != "CurrentPublished" {
		t.Fatalf("assessment=(%+v,%v)", assessment, err)
	}
	second, err := ApplyRoot(root, 64, 1024)
	if err != nil || !second.ReadyForOpen || !second.CurrentMayBeVisible || second.CurrentPublished {
		t.Fatalf("retry of completed namespace receipt=%+v err=%v", second, err)
	}
	for _, name := range []string{"LOCK", storageleveldbbootstrapplan.CurrentName, storageleveldbbootstrapplan.ManifestName, storageleveldbbootstrapplan.WALName} {
		if _, err := os.Lstat(filepath.Join(path, name)); err != nil {
			t.Fatalf("missing %s: %v", name, err)
		}
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestApplyRootResumesExistingManifestSuffix(t *testing.T) {
	path := t.TempDir()
	root := openRoot(t, path)
	bootstrap, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	prefix := bootstrap.Manifest[:7]
	manifestPath := filepath.Join(path, bootstrap.ManifestName)
	if err := os.WriteFile(manifestPath, prefix, 0600); err != nil {
		t.Fatal(err)
	}
	receipt, err := ApplyRoot(root, 64, 1024)
	if err != nil || !receipt.ReadyForOpen || !receipt.CurrentPublished {
		t.Fatalf("receipt=%+v err=%v", receipt, err)
	}
	manifest, err := os.ReadFile(manifestPath)
	if err != nil || string(manifest) != string(bootstrap.Manifest) {
		t.Fatalf("manifest=%x err=%v want=%x", manifest, err, bootstrap.Manifest)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestApplyRootBusyWinsBeforeForeignNamespaceAssessment(t *testing.T) {
	path := t.TempDir()
	orphan := filepath.Join(path, "foreign.bin")
	if err := os.WriteFile(orphan, []byte("preserve"), 0600); err != nil {
		t.Fatal(err)
	}
	heldRoot := openRoot(t, path)
	lease, err := storageleveldbdirectorylock.Acquire(heldRoot)
	if err != nil {
		t.Fatal(err)
	}
	callerRoot := openRoot(t, path)
	_, session, err := ApplyRootWithSession(callerRoot, 64, 1024)
	if !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("ApplyRoot error=%v, want ErrBusy before reading foreign entry", err)
	}
	if session != nil {
		t.Fatal("failed ApplyRootWithSession returned a session")
	}
	contents, readErr := os.ReadFile(orphan)
	if readErr != nil || string(contents) != "preserve" {
		t.Fatalf("foreign entry=%q err=%v", contents, readErr)
	}
	for _, name := range []string{storageleveldbbootstrapplan.CurrentName, storageleveldbbootstrapplan.ManifestName, storageleveldbbootstrapplan.WALName, "000001.dbtmp"} {
		if _, err := os.Lstat(filepath.Join(path, name)); !errors.Is(err, os.ErrNotExist) {
			t.Fatalf("contention created %s: %v", name, err)
		}
	}
	if err := callerRoot.Close(); err != nil {
		t.Fatal(err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := heldRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestApplyRootRefusesUnrecognizedNamespaceWithoutBootstrapEffects(t *testing.T) {
	path := t.TempDir()
	orphanPath := filepath.Join(path, "000007.log")
	if err := os.WriteFile(orphanPath, []byte("orphan-bytes"), 0600); err != nil {
		t.Fatal(err)
	}
	root := openRoot(t, path)
	_, session, err := ApplyRootWithSession(root, 64, 1024)
	if !errors.Is(err, storageleveldbbootstraplinuxassess.ErrUnrecognized) {
		t.Fatalf("ApplyRoot error=%v", err)
	}
	if session != nil {
		t.Fatal("unrecognized namespace returned a live session")
	}
	contents, readErr := os.ReadFile(orphanPath)
	if readErr != nil || string(contents) != "orphan-bytes" {
		t.Fatalf("orphan entry=%q err=%v", contents, readErr)
	}
	for _, name := range []string{storageleveldbbootstrapplan.CurrentName, storageleveldbbootstrapplan.ManifestName, storageleveldbbootstrapplan.WALName, "000001.dbtmp"} {
		if _, err := os.Lstat(filepath.Join(path, name)); !errors.Is(err, os.ErrNotExist) {
			t.Fatalf("unrecognized namespace created %s: %v", name, err)
		}
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestApplyRootReleasesLeaseAfterInvalidLimits(t *testing.T) {
	path := t.TempDir()
	root := openRoot(t, path)
	_, session, err := ApplyRootWithSession(root, 0, 0)
	if err == nil {
		t.Fatal("invalid limits unexpectedly succeeded")
	}
	if session != nil {
		t.Fatal("invalid limits returned a session")
	}
	receipt, err := ApplyRoot(root, 64, 1024)
	if err != nil || !receipt.ReadyForOpen {
		t.Fatalf("second ApplyRoot receipt=%+v err=%v; lease may have leaked", receipt, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestApplyRootWithSessionKeepsLeaseOnMovedDirectoryUntilClose(t *testing.T) {
	parent := t.TempDir()
	oldPath := filepath.Join(parent, "before")
	movedPath := filepath.Join(parent, "moved")
	if err := os.Mkdir(oldPath, 0700); err != nil {
		t.Fatal(err)
	}
	root := openRoot(t, oldPath)
	if err := os.Rename(oldPath, movedPath); err != nil {
		t.Fatal(err)
	}
	receipt, session, err := ApplyRootWithSession(root, 64, 1024)
	if err != nil || session == nil || !receipt.ReadyForOpen {
		t.Fatalf("receipt=%+v session=%p err=%v", receipt, session, err)
	}
	snapshot, err := session.Snapshot()
	if err != nil || !snapshot.Current.Present {
		t.Fatalf("returned assessment session snapshot=%+v err=%v", snapshot, err)
	}
	contender := openRoot(t, movedPath)
	lease, err := storageleveldbdirectorylock.Acquire(contender)
	if err == nil {
		_ = lease.Close()
		t.Fatal("second owner acquired the moved directory while returned session was live")
	}
	if !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("second owner acquire error=%v, want ErrBusy", err)
	}
	if err := contender.Close(); err != nil {
		t.Fatal(err)
	}

	copyOfSession := *session
	if err := session.Close(); err != nil {
		t.Fatal(err)
	}
	if err := copyOfSession.Close(); err != nil {
		t.Fatalf("copied session close=%v", err)
	}
	reopened := openRoot(t, movedPath)
	lease, err = storageleveldbdirectorylock.Acquire(reopened)
	if err != nil {
		t.Fatalf("lease remained held after returned session Close: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := reopened.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestApplyRootFollowsBorrowedDirectoryIdentityAfterRename(t *testing.T) {
	parent := t.TempDir()
	oldPath := filepath.Join(parent, "before")
	movedPath := filepath.Join(parent, "moved")
	if err := os.Mkdir(oldPath, 0700); err != nil {
		t.Fatal(err)
	}
	root := openRoot(t, oldPath)
	if err := os.Rename(oldPath, movedPath); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(oldPath, 0700); err != nil {
		t.Fatal(err)
	}
	receipt, err := ApplyRoot(root, 64, 1024)
	if err != nil || !receipt.ReadyForOpen {
		t.Fatalf("receipt=%+v err=%v", receipt, err)
	}
	if _, err := os.Lstat(filepath.Join(movedPath, storageleveldbbootstrapplan.CurrentName)); err != nil {
		t.Fatalf("held original directory was not initialized: %v", err)
	}
	if _, err := os.Lstat(filepath.Join(oldPath, storageleveldbbootstrapplan.CurrentName)); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("replacement directory was changed: %v", err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestApplyRootNilRoot(t *testing.T) {
	if _, err := ApplyRoot(nil, 64, 1024); err != ErrNilRoot {
		t.Fatalf("nil root error=%v", err)
	}
	if _, session, err := ApplyRootWithSession(nil, 64, 1024); err != ErrNilRoot || session != nil {
		t.Fatalf("nil retained call session=%p error=%v", session, err)
	}
}

func TestRetryCallbackErrorsReturnLiteralNilFiles(t *testing.T) {
	path := t.TempDir()
	root := openRoot(t, path)
	adapter, err := storageleveldbbootstraplinuxdirectory.Open(root)
	if err != nil {
		t.Fatal(err)
	}
	callbacks := retryCallbacks{adapter: adapter}
	file, err := callbacks.OpenExisting(storageleveldbbootstrapplan.ManifestName)
	if file != nil || !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("missing OpenExisting=(%#v,%v), want nil interface and not-exist", file, err)
	}
	file, err = callbacks.CreateExclusive(storageleveldbbootstrapplan.WALName, 0600)
	if err != nil || file == nil {
		t.Fatalf("first CreateExclusive=(%#v,%v)", file, err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	file, err = callbacks.CreateExclusive(storageleveldbbootstrapplan.WALName, 0600)
	if file != nil || err != unix.EEXIST {
		t.Fatalf("duplicate CreateExclusive=(%#v,%v), want nil interface and EEXIST", file, err)
	}
	if err := adapter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func openRoot(t *testing.T, path string) *os.Root {
	t.Helper()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	return root
}
