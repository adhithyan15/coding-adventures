package storageleveldbdirectorylock

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"reflect"
)

var (
	errAcquiredFileMissing = errors.New("LevelDB directory lock: acquisition returned no file")
	errAcquiredInfoMissing = errors.New("LevelDB directory lock: stat returned no file info")
)

// acquisitionFile exposes only the admission operations. The Linux wrapper
// keeps its *os.File and descriptor access private; test files implement the
// same protocol without manufacturing a native descriptor.
type acquisitionFile interface {
	io.Closer
	Stat() (fs.FileInfo, error)
	acquireLock() error
}

// acquisitionLifecycle injects each operation in one acquisition call. It is
// private and per-call: no global test hooks or ambient resource lookups exist.
type acquisitionLifecycle struct {
	open  func(*os.Root) (acquisitionFile, error)
	stat  func(acquisitionFile) (fs.FileInfo, error)
	lock  func(acquisitionFile) error
	close func(acquisitionFile) error
}

// acquireWithLifecycle folds the same ordering into injected operations for
// both the Linux adapter and table-driven refusal tests. Receipt fields are
// written at the call site they describe, so a refused Close never implies
// that the underlying resource is physically gone.
func acquireWithLifecycle(root *os.Root, lifecycle acquisitionLifecycle) (Lease, AcquisitionReceipt, error) {
	file, err := lifecycle.open(root)
	if err != nil {
		return Lease{}, AcquisitionReceipt{}, err
	}
	if nilAcquisitionFile(file) {
		return Lease{}, AcquisitionReceipt{}, errAcquiredFileMissing
	}

	receipt := AcquisitionReceipt{HandleAcquired: true}
	info, err := lifecycle.stat(file)
	if err != nil {
		return Lease{}, closeAfterAcquisitionRefusal(file, receipt, lifecycle), err
	}
	if nilFileInfo(info) {
		return Lease{}, closeAfterAcquisitionRefusal(file, receipt, lifecycle), errAcquiredInfoMissing
	}
	if !info.Mode().IsRegular() {
		return Lease{}, closeAfterAcquisitionRefusal(file, receipt, lifecycle), ErrNotRegular
	}
	if err := lifecycle.lock(file); err != nil {
		return Lease{}, closeAfterAcquisitionRefusal(file, receipt, lifecycle), err
	}

	receipt.LeaseTransferred = true
	return Lease{state: &leaseState{file: file}}, receipt, nil
}

func closeAfterAcquisitionRefusal(file acquisitionFile, receipt AcquisitionReceipt, lifecycle acquisitionLifecycle) AcquisitionReceipt {
	receipt.CloseAttempted = true
	receipt.CloseError = lifecycle.close(file)
	return receipt
}

// A typed nil inside an interface is still a missing resource. Production
// normalizes *os.File before conversion; this check also makes the private
// seam refuse typed-nil fakes before any Stat, lock, or Close callback.
func nilAcquisitionFile(file acquisitionFile) bool {
	return nilInterface(file)
}

func nilFileInfo(info fs.FileInfo) bool {
	return nilInterface(info)
}

func nilInterface(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	switch reflected.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return reflected.IsNil()
	default:
		return false
	}
}
