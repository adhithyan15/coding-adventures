//go:build linux

package storageleveldbdirectorylock

import (
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"sync"
	"syscall"
	"testing"
)

func openRoot(t *testing.T, path string) *os.Root {
	t.Helper()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = root.Close() })
	return root
}

func requireBusy(t *testing.T, root *os.Root) {
	t.Helper()
	lease, err := Acquire(root)
	if err == nil {
		_ = lease.Close()
		t.Fatal("Acquire unexpectedly succeeded while lock was held")
	}
	if !errors.Is(err, ErrBusy) {
		t.Fatalf("Acquire error=%v, want ErrBusy", err)
	}
	if !errors.Is(err, syscall.EAGAIN) && !errors.Is(err, syscall.EACCES) {
		t.Fatalf("busy error does not unwrap to flock errno: %v", err)
	}
	var busy *BusyError
	if !errors.As(err, &busy) || busy.Unwrap() == nil {
		t.Fatalf("busy error lacks raw cause: %#v", err)
	}
	if busy.Error() == "" {
		t.Fatal("BusyError.Error returned an empty message")
	}
}

func TestAcquireContentionCopyCloseAndReuse(t *testing.T) {
	path := t.TempDir()
	root := openRoot(t, path)
	lease, err := Acquire(root)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(path, "LOCK")); err != nil {
		t.Fatalf("LOCK not retained: %v", err)
	}
	requireBusy(t, openRoot(t, path))
	copyLease := lease
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := copyLease.Close(); err != nil {
		t.Fatal(err)
	}
	next, err := Acquire(openRoot(t, path))
	if err != nil {
		t.Fatalf("fresh acquire after close: %v", err)
	}
	if err := next.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestConcurrentIndependentRootsHaveOneWinner(t *testing.T) {
	path := t.TempDir()
	const contenders = 12
	start := make(chan struct{})
	results := make(chan error, contenders)
	leases := make(chan Lease, contenders)
	var wg sync.WaitGroup
	for range contenders {
		wg.Add(1)
		go func() {
			defer wg.Done()
			root, err := os.OpenRoot(path)
			if err != nil {
				results <- err
				return
			}
			defer root.Close()
			<-start
			lease, err := Acquire(root)
			if err != nil {
				results <- err
				return
			}
			leases <- lease
		}()
	}
	close(start)
	wg.Wait()
	close(results)
	close(leases)
	winners := 0
	for lease := range leases {
		winners++
		_ = lease.Close()
	}
	if winners != 1 {
		t.Fatalf("winners=%d, want exactly one", winners)
	}
	for err := range results {
		if !errors.Is(err, ErrBusy) {
			t.Fatalf("contender error=%v, want ErrBusy", err)
		}
	}
}

func TestHardlinkAliasSharesKernelIdentity(t *testing.T) {
	first, alias := t.TempDir(), t.TempDir()
	if err := os.WriteFile(filepath.Join(first, "LOCK"), nil, 0644); err != nil {
		t.Fatal(err)
	}
	if err := os.Link(filepath.Join(first, "LOCK"), filepath.Join(alias, "LOCK")); err != nil {
		t.Fatal(err)
	}
	lease, err := Acquire(openRoot(t, first))
	if err != nil {
		t.Fatal(err)
	}
	requireBusy(t, openRoot(t, alias))
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestHeldInodeSurvivesDirectoryRenameAndUnrelatedClose(t *testing.T) {
	parent := t.TempDir()
	oldPath, movedPath := filepath.Join(parent, "old"), filepath.Join(parent, "moved")
	if err := os.Mkdir(oldPath, 0755); err != nil {
		t.Fatal(err)
	}
	root := openRoot(t, oldPath)
	lease, err := Acquire(root)
	if err != nil {
		t.Fatal(err)
	}
	unrelated, err := os.Open(filepath.Join(oldPath, "LOCK"))
	if err != nil {
		t.Fatal(err)
	}
	if err := unrelated.Close(); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(oldPath, movedPath); err != nil {
		t.Fatal(err)
	}
	requireBusy(t, openRoot(t, movedPath))
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	next, err := Acquire(openRoot(t, movedPath))
	if err != nil {
		t.Fatalf("reacquire renamed inode: %v", err)
	}
	_ = next.Close()
}

func TestRejectsFIFOWithoutBlocking(t *testing.T) {
	path := t.TempDir()
	if err := syscall.Mkfifo(filepath.Join(path, "LOCK"), 0600); err != nil {
		t.Fatal(err)
	}
	root := openRoot(t, path)
	if _, err := Acquire(root); !errors.Is(err, ErrNotRegular) {
		t.Fatalf("Acquire error=%v, want ErrNotRegular", err)
	}
	if err := os.Remove(filepath.Join(path, "LOCK")); err != nil {
		t.Fatal(err)
	}
	lease, err := Acquire(root)
	if err != nil {
		t.Fatalf("acquire after refusing FIFO: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenRefusalDoesNotPoisonLaterAcquire(t *testing.T) {
	path := t.TempDir()
	if err := os.Mkdir(filepath.Join(path, "LOCK"), 0700); err != nil {
		t.Fatal(err)
	}
	root := openRoot(t, path)
	if _, err := Acquire(root); err == nil {
		t.Fatal("Acquire accepted a directory named LOCK")
	}
	if err := os.Remove(filepath.Join(path, "LOCK")); err != nil {
		t.Fatal(err)
	}
	lease, err := Acquire(root)
	if err != nil {
		t.Fatalf("Acquire after open refusal: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestAcquireWithReceiptOpenFailureHasNoHandleClaim(t *testing.T) {
	root := openRoot(t, t.TempDir())
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	lease, receipt, err := AcquireWithReceipt(root)
	if err == nil || lease.state != nil || receipt != (AcquisitionReceipt{}) {
		t.Fatalf("closed-root acquire=(%v,%+v,%v), want error and zero receipt", lease.state, receipt, err)
	}
}

func TestLinuxAcquisitionAdapterPreservesNonBusyLockError(t *testing.T) {
	file, err := os.CreateTemp(t.TempDir(), "closed-lock-file-*")
	if err != nil {
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	err = (&linuxAcquisitionFile{file: file}).acquireLock()
	if err == nil || errors.Is(err, ErrBusy) || !errors.Is(err, syscall.EBADF) {
		t.Fatalf("closed-file lock error=%v, want raw EBADF", err)
	}
}

func TestChildProcessObservesBusyLock(t *testing.T) {
	if path := os.Getenv("LEVELDB_LOCK_CHILD"); path != "" {
		root, err := os.OpenRoot(path)
		if err != nil {
			t.Fatal(err)
		}
		defer root.Close()
		if _, err := Acquire(root); !errors.Is(err, ErrBusy) {
			t.Fatalf("child Acquire error=%v, want ErrBusy", err)
		}
		return
	}
	path := t.TempDir()
	lease, err := Acquire(openRoot(t, path))
	if err != nil {
		t.Fatal(err)
	}
	defer lease.Close()
	cmd := exec.Command(os.Args[0], "-test.run=^TestChildProcessObservesBusyLock$")
	cmd.Env = append(os.Environ(), "LEVELDB_LOCK_CHILD="+path)
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("child lock check: %v\n%s", err, output)
	}
}

func TestNilAndZeroLease(t *testing.T) {
	if _, err := Acquire(nil); !errors.Is(err, ErrNilRoot) {
		t.Fatalf("nil root error=%v", err)
	}
	if lease, receipt, err := AcquireWithReceipt(nil); lease.state != nil || receipt != (AcquisitionReceipt{}) || err != ErrNilRoot {
		t.Fatalf("receipt nil root=(%v,%+v,%v)", lease.state, receipt, err)
	}
	var lease Lease
	if err := lease.Close(); err != nil {
		t.Fatalf("zero Close=%v", err)
	}
}

func TestAcquireWithReceiptProductionTransferAndBusyCleanup(t *testing.T) {
	path := t.TempDir()
	root := openRoot(t, path)
	lease, receipt, err := AcquireWithReceipt(root)
	if err != nil {
		t.Fatal(err)
	}
	want := AcquisitionReceipt{HandleAcquired: true, LeaseTransferred: true}
	if receipt != want {
		t.Fatalf("success receipt=%+v, want %+v", receipt, want)
	}
	busyLease, busyReceipt, busyErr := AcquireWithReceipt(openRoot(t, path))
	if busyLease.state != nil || !errors.Is(busyErr, ErrBusy) {
		t.Fatalf("busy acquire=(%v,%+v,%v)", busyLease.state, busyReceipt, busyErr)
	}
	if busyReceipt != (AcquisitionReceipt{HandleAcquired: true, CloseAttempted: true}) {
		t.Fatalf("busy receipt=%+v", busyReceipt)
	}
	var cause *BusyError
	if !errors.As(busyErr, &cause) || (!errors.Is(busyErr, syscall.EAGAIN) && !errors.Is(busyErr, syscall.EACCES)) {
		t.Fatalf("busy error lost its OS cause: %v", busyErr)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
}
