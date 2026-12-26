//go:build !linux

package storageleveldbdirectorylock

import (
	"errors"
	"os"
	"testing"
)

func TestUnsupportedAcquireHasNoFilesystemEffects(t *testing.T) {
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	if _, err := Acquire(root); !errors.Is(err, ErrUnsupported) {
		t.Fatalf("Acquire error=%v, want ErrUnsupported", err)
	}
	if lease, receipt, err := AcquireWithReceipt(root); lease.state != nil || receipt != (AcquisitionReceipt{}) || !errors.Is(err, ErrUnsupported) {
		t.Fatalf("AcquireWithReceipt=(%v,%+v,%v), want unsupported zero result", lease.state, receipt, err)
	}
	if lease, receipt, err := AcquireWithReceipt(nil); lease.state != nil || receipt != (AcquisitionReceipt{}) || err != ErrNilRoot {
		t.Fatalf("nil-root precedence=(%v,%+v,%v)", lease.state, receipt, err)
	}
	if _, err := root.Open("LOCK"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("unsupported Acquire touched LOCK: open error=%v", err)
	}
}
