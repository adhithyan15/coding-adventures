package storageleveldbdirectorylock

import (
	"errors"
	"io/fs"
	"os"
	"reflect"
	"syscall"
	"testing"
	"time"
)

type acquisitionTestInfo struct{ mode fs.FileMode }

func (info acquisitionTestInfo) Name() string       { return "LOCK" }
func (info acquisitionTestInfo) Size() int64        { return 0 }
func (info acquisitionTestInfo) Mode() fs.FileMode  { return info.mode }
func (info acquisitionTestInfo) ModTime() time.Time { return time.Time{} }
func (info acquisitionTestInfo) IsDir() bool        { return info.mode.IsDir() }
func (info acquisitionTestInfo) Sys() any           { return nil }

type acquisitionTestFile struct {
	closeErr   error
	closeCalls int
}

type valueAcquisitionFile struct{}

func (valueAcquisitionFile) Stat() (fs.FileInfo, error) {
	return acquisitionTestInfo{mode: 0600}, nil
}
func (valueAcquisitionFile) Close() error       { return nil }
func (valueAcquisitionFile) acquireLock() error { return nil }

func (*acquisitionTestFile) Stat() (fs.FileInfo, error) {
	return acquisitionTestInfo{mode: 0600}, nil
}

func (*acquisitionTestFile) acquireLock() error { return nil }

func (file *acquisitionTestFile) Close() error {
	file.closeCalls++
	return file.closeErr
}

type acquisitionTestLifecycle struct {
	file       acquisitionFile
	openErr    error
	statErr    error
	info       fs.FileInfo
	nilInfo    bool
	lockErr    error
	closeErr   error
	order      []string
	openCalls  int
	statCalls  int
	lockCalls  int
	closeCalls int
}

func (script *acquisitionTestLifecycle) lifecycle() acquisitionLifecycle {
	return acquisitionLifecycle{
		open: func(_ *os.Root) (acquisitionFile, error) {
			script.order = append(script.order, "open")
			script.openCalls++
			if script.openErr != nil {
				return nil, script.openErr
			}
			return script.file, script.openErr
		},
		stat: func(_ acquisitionFile) (fs.FileInfo, error) {
			script.order = append(script.order, "stat")
			script.statCalls++
			if script.statErr != nil || script.info != nil || script.nilInfo {
				return script.info, script.statErr
			}
			return script.file.Stat()
		},
		lock: func(file acquisitionFile) error {
			script.order = append(script.order, "lock")
			script.lockCalls++
			if script.lockErr != nil {
				return script.lockErr
			}
			return file.acquireLock()
		},
		close: func(file acquisitionFile) error {
			script.order = append(script.order, "close")
			script.closeCalls++
			if script.closeErr != nil {
				return script.closeErr
			}
			return file.Close()
		},
	}
}

func TestAcquisitionReceiptFailureMatrixPreservesPrimaryAndCleanup(t *testing.T) {
	openErr := errors.New("open refusal")
	statErr := errors.New("stat refusal")
	cleanupErr := errors.New("close refusal")
	lockErr := errors.New("lock refusal")
	busyErr := &BusyError{cause: syscall.EAGAIN}
	regular := acquisitionTestInfo{mode: 0600}
	directory := acquisitionTestInfo{mode: fs.ModeDir | 0700}

	tests := []struct {
		name              string
		openErr           error
		statErr           error
		info              fs.FileInfo
		lockErr           error
		closeErr          error
		primary           error
		handleAcquired    bool
		closeAttempted    bool
		wantOpenCalls     int
		wantStatCalls     int
		wantLockCalls     int
		wantCloseCalls    int
		wantLeaseTransfer bool
	}{
		{name: "open-error", openErr: openErr, primary: openErr, wantOpenCalls: 1},
		{name: "stat-error-and-close-error", statErr: statErr, closeErr: cleanupErr, primary: statErr, handleAcquired: true, closeAttempted: true, wantOpenCalls: 1, wantStatCalls: 1, wantCloseCalls: 1},
		{name: "nonregular-and-close-error", info: directory, closeErr: cleanupErr, primary: ErrNotRegular, handleAcquired: true, closeAttempted: true, wantOpenCalls: 1, wantStatCalls: 1, wantCloseCalls: 1},
		{name: "lock-error-and-close-error", info: regular, lockErr: lockErr, closeErr: cleanupErr, primary: lockErr, handleAcquired: true, closeAttempted: true, wantOpenCalls: 1, wantStatCalls: 1, wantLockCalls: 1, wantCloseCalls: 1},
		{name: "busy-error-identity", info: regular, lockErr: busyErr, closeErr: cleanupErr, primary: busyErr, handleAcquired: true, closeAttempted: true, wantOpenCalls: 1, wantStatCalls: 1, wantLockCalls: 1, wantCloseCalls: 1},
		{name: "success", handleAcquired: true, wantOpenCalls: 1, wantStatCalls: 1, wantLockCalls: 1, wantLeaseTransfer: true},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			file := &acquisitionTestFile{}
			script := &acquisitionTestLifecycle{file: file, openErr: test.openErr, statErr: test.statErr, info: test.info, lockErr: test.lockErr, closeErr: test.closeErr}
			lease, receipt, err := acquireWithLifecycle(nil, script.lifecycle())
			if err != test.primary {
				t.Fatalf("primary error=%v, want exact %v", err, test.primary)
			}
			if receipt.HandleAcquired != test.handleAcquired || receipt.CloseAttempted != test.closeAttempted || receipt.LeaseTransferred != test.wantLeaseTransfer {
				t.Fatalf("receipt=%+v", receipt)
			}
			if test.closeAttempted && receipt.CloseError != test.closeErr {
				t.Fatalf("cleanup error=%v, want exact %v", receipt.CloseError, test.closeErr)
			}
			if script.openCalls != test.wantOpenCalls || script.statCalls != test.wantStatCalls || script.lockCalls != test.wantLockCalls || script.closeCalls != test.wantCloseCalls {
				t.Fatalf("calls open=%d stat=%d lock=%d close=%d", script.openCalls, script.statCalls, script.lockCalls, script.closeCalls)
			}
			if !reflect.DeepEqual(script.order, wantOrder(test.wantOpenCalls, test.wantStatCalls, test.wantLockCalls, test.wantCloseCalls)) {
				t.Fatalf("order=%v", script.order)
			}
			if test.wantLeaseTransfer {
				if lease.state == nil {
					t.Fatal("successful acquisition did not return a lease")
				}
			} else if lease.state != nil {
				t.Fatal("refused acquisition returned a lease")
			}
		})
	}
}

func TestAcquisitionReceiptSuccessTransfersOneCloseOwner(t *testing.T) {
	file := &acquisitionTestFile{}
	script := &acquisitionTestLifecycle{file: file}
	lease, receipt, err := acquireWithLifecycle(nil, script.lifecycle())
	if err != nil {
		t.Fatal(err)
	}
	want := AcquisitionReceipt{HandleAcquired: true, LeaseTransferred: true}
	if receipt != want || script.closeCalls != 0 {
		t.Fatalf("receipt=%+v calls=%+v", receipt, script)
	}
	copyLease := lease
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := copyLease.Close(); err != nil {
		t.Fatal(err)
	}
	if file.closeCalls != 1 || script.closeCalls != 0 {
		t.Fatalf("lease close calls=%d, failure-cleanup callback calls=%d", file.closeCalls, script.closeCalls)
	}
}

func TestAcquisitionReceiptAcceptsValueResourceWithoutNativeDescriptor(t *testing.T) {
	script := &acquisitionTestLifecycle{
		file: valueAcquisitionFile{},
		info: acquisitionTestInfo{mode: 0600},
	}
	lease, receipt, err := acquireWithLifecycle(nil, script.lifecycle())
	if err != nil {
		t.Fatal(err)
	}
	if receipt != (AcquisitionReceipt{HandleAcquired: true, LeaseTransferred: true}) {
		t.Fatalf("receipt=%+v", receipt)
	}
	if err := lease.Close(); err != nil || script.closeCalls != 0 {
		t.Fatalf("lease Close=%v cleanup callback calls=%d", err, script.closeCalls)
	}
}

func TestAcquisitionReceiptRejectsNilAndTypedNilBeforeUse(t *testing.T) {
	var typedNil *acquisitionTestFile
	for _, test := range []struct {
		name string
		file acquisitionFile
	}{{name: "nil", file: nil}, {name: "typed-nil", file: typedNil}} {
		t.Run(test.name, func(t *testing.T) {
			script := &acquisitionTestLifecycle{file: test.file}
			lease, receipt, err := acquireWithLifecycle(nil, script.lifecycle())
			if lease.state != nil || !errors.Is(err, errAcquiredFileMissing) || receipt != (AcquisitionReceipt{}) {
				t.Fatalf("acquire=(%v,%+v,%v)", lease.state, receipt, err)
			}
			if script.openCalls != 1 || script.statCalls != 0 || script.lockCalls != 0 || script.closeCalls != 0 {
				t.Fatalf("nil handle callbacks=%+v", script)
			}
		})
	}
}

func TestAcquisitionReceiptRejectsNilInfoWithOneCleanupAttempt(t *testing.T) {
	closeErr := errors.New("close refused")
	var typedNil *acquisitionTestInfo
	for _, test := range []struct {
		name string
		info fs.FileInfo
		nil  bool
	}{{name: "nil-info", nil: true}, {name: "typed-nil-info", info: typedNil}} {
		t.Run(test.name, func(t *testing.T) {
			script := &acquisitionTestLifecycle{file: &acquisitionTestFile{}, info: test.info, nilInfo: test.nil, closeErr: closeErr}
			lease, receipt, err := acquireWithLifecycle(nil, script.lifecycle())
			if lease.state != nil || err != errAcquiredInfoMissing {
				t.Fatalf("acquire=(%v,%+v,%v)", lease.state, receipt, err)
			}
			if receipt != (AcquisitionReceipt{HandleAcquired: true, CloseAttempted: true, CloseError: closeErr}) {
				t.Fatalf("receipt=%+v", receipt)
			}
			if script.lockCalls != 0 || script.closeCalls != 1 {
				t.Fatalf("nil-info callbacks=%+v", script)
			}
		})
	}
}

func FuzzAcquireWithReceiptLifecycle(f *testing.F) {
	for _, seed := range [][]byte{{0}, {1, 1}, {2, 1}, {3, 1}, {4, 1}, {5, 1}, {255, 1}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 8 {
			data = data[:8]
		}
		phase := byte(0)
		if len(data) > 0 {
			phase = data[0] % 6
		}
		closeRefuses := len(data) > 1 && data[1]&1 != 0
		primary := errors.New("primary")
		cleanup := errors.New("cleanup")
		file := &acquisitionTestFile{}
		script := &acquisitionTestLifecycle{file: file}
		wantReceipt := AcquisitionReceipt{}
		var wantErr error
		switch phase {
		case 0:
			script.openErr = primary
			wantErr = primary
		case 1:
			script.statErr = primary
			script.closeErr = chooseCloseError(closeRefuses, cleanup)
			wantReceipt = AcquisitionReceipt{HandleAcquired: true, CloseAttempted: true, CloseError: script.closeErr}
			wantErr = primary
		case 2:
			script.info = acquisitionTestInfo{mode: fs.ModeDir | 0700}
			script.closeErr = chooseCloseError(closeRefuses, cleanup)
			wantReceipt = AcquisitionReceipt{HandleAcquired: true, CloseAttempted: true, CloseError: script.closeErr}
			wantErr = ErrNotRegular
		case 3:
			script.lockErr = primary
			script.closeErr = chooseCloseError(closeRefuses, cleanup)
			wantReceipt = AcquisitionReceipt{HandleAcquired: true, CloseAttempted: true, CloseError: script.closeErr}
			wantErr = primary
		case 4:
			wantReceipt = AcquisitionReceipt{HandleAcquired: true, LeaseTransferred: true}
		case 5:
			script.file = nil
			wantErr = errAcquiredFileMissing
		}
		lease, receipt, err := acquireWithLifecycle(nil, script.lifecycle())
		if err != wantErr || receipt != wantReceipt {
			t.Fatalf("phase=%d got=(%+v,%v) want=(%+v,%v)", phase, receipt, err, wantReceipt, wantErr)
		}
		if (lease.state != nil) != wantReceipt.LeaseTransferred {
			t.Fatalf("phase=%d lease state=%v receipt=%+v", phase, lease.state, receipt)
		}
		if wantReceipt.CloseAttempted && script.closeCalls != 1 {
			t.Fatalf("phase=%d close calls=%d", phase, script.closeCalls)
		}
	})
}

func chooseCloseError(refuses bool, err error) error {
	if refuses {
		return err
	}
	return nil
}

func wantOrder(openCalls, statCalls, lockCalls, closeCalls int) []string {
	order := []string{}
	if openCalls != 0 {
		order = append(order, "open")
	}
	if statCalls != 0 {
		order = append(order, "stat")
	}
	if lockCalls != 0 {
		order = append(order, "lock")
	}
	if closeCalls != 0 {
		order = append(order, "close")
	}
	return order
}
