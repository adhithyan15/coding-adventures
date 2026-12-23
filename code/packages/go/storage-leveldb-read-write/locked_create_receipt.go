package storageleveldbreadwrite

import (
	"errors"
	"io"
	"os"
	"reflect"

	storageleveldbbootstraplinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-directory"
	storageleveldbbootstrappublish "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbwallinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-linux-directory"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
)

var errLockedCreateLifecycleInvalid = errors.New("LevelDB locked create: invalid lifecycle result")

// CreateLockedResourceReceipt reports helper-level ownership and one optional
// Close call. CloseError is the exact method result, not evidence of physical
// release.
type CreateLockedResourceReceipt struct {
	Acquired       bool
	Transferred    bool
	CloseAttempted bool
	CloseError     error
}

// CreateLockedReceipt combines lower lock-acquisition evidence with the
// bootstrap and OpenRoot receipts and outer resource ownership observations.
type CreateLockedReceipt struct {
	Acquisition      storageleveldbdirectorylock.AcquisitionReceipt
	Bootstrap        storageleveldbbootstrappublish.Receipt
	OpenAttempted    bool
	Recovery         storageleveldbwaltailrestore.Receipt
	DirectoryLease   CreateLockedResourceReceipt
	BootstrapAdapter CreateLockedResourceReceipt
	RotationAdapter  CreateLockedResourceReceipt
}

type createBootstrapDirectory interface {
	storageleveldbbootstrappublish.Directory
	Close() error
}

type lockedCreateLifecycle struct {
	acquireLease  func(*os.Root) (io.Closer, storageleveldbdirectorylock.AcquisitionReceipt, error)
	checkFresh    func(*os.Root) error
	openBootstrap func(*os.Root) (createBootstrapDirectory, error)
	publish       func(createBootstrapDirectory, int, uint32) (storageleveldbbootstrappublish.Receipt, error)
	openRotation  func(*os.Root) (rotationDirectory, error)
	openRoot      func(*os.Root, storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error)
	openFlushRoot func(*os.Root) (*os.Root, error)
}

func productionLockedCreateLifecycle() lockedCreateLifecycle {
	return lockedCreateLifecycle{
		acquireLease: func(root *os.Root) (io.Closer, storageleveldbdirectorylock.AcquisitionReceipt, error) {
			lease, receipt, err := storageleveldbdirectorylock.AcquireWithReceipt(root)
			if err != nil {
				return nil, receipt, err
			}
			return lease, receipt, nil
		},
		checkFresh: func(root *os.Root) error { return checkFreshCreateDirectory(root) },
		openBootstrap: func(root *os.Root) (createBootstrapDirectory, error) {
			adapter, err := storageleveldbbootstraplinuxdirectory.Open(root)
			if adapter == nil {
				return nil, err
			}
			return adapter, err
		},
		publish: func(directory createBootstrapDirectory, manifestMax int, fieldMax uint32) (storageleveldbbootstrappublish.Receipt, error) {
			return storageleveldbbootstrappublish.Publish(directory, manifestMax, fieldMax)
		},
		openRotation: func(root *os.Root) (rotationDirectory, error) {
			adapter, err := storageleveldbwallinuxdirectory.Open(root)
			if adapter == nil {
				return nil, err
			}
			return adapter, err
		},
		openRoot: func(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {
			return OpenRoot(root, limits)
		},
		openFlushRoot: func(root *os.Root) (*os.Root, error) { return root.OpenRoot(".") },
	}
}

// CreateLockedRootWithReceipt atomically publishes a new minimal database
// while holding the directory LOCK and reports helper-observed acquisition,
// publication, recovery, cleanup, and transfer facts. The receipt does not
// prove physical resource release or authorize retry or removal.
func CreateLockedRootWithReceipt(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, CreateLockedReceipt, error) {
	return createLockedRootWithLifecycle(root, limits, productionLockedCreateLifecycle())
}

// CreateLockedRootWithDirectoryBudgetReceipt bounds the fresh-create
// inventory before bootstrap publication. The count includes the LOCK entry
// acquired immediately before the inventory stream opens. It does not bound
// the later, unchanged OpenRoot recovery discovery snapshot.
func CreateLockedRootWithDirectoryBudgetReceipt(root *os.Root, limits storageleveldbdirectoryrecovery.Limits, maxDirectoryEntries uint64) (DB, CreateLockedReceipt, error) {
	lifecycle := productionLockedCreateLifecycle()
	lifecycle.checkFresh = func(root *os.Root) error {
		return checkFreshCreateDirectoryBounded(root, maxDirectoryEntries)
	}
	return createLockedRootWithLifecycle(root, limits, lifecycle)
}

func createLockedRootWithLifecycle(root *os.Root, limits storageleveldbdirectoryrecovery.Limits, lifecycle lockedCreateLifecycle) (DB, CreateLockedReceipt, error) {
	var receipt CreateLockedReceipt
	if root == nil {
		return DB{}, receipt, ErrNilDirectory
	}
	lease, acquisition, err := lifecycle.acquireLease(root)
	receipt.Acquisition = acquisition
	if err != nil {
		return DB{}, receipt, err
	}
	if nilCloser(lease) {
		return DB{}, receipt, errLockedCreateLifecycleInvalid
	}
	receipt.DirectoryLease.Acquired = true

	closeLease := func() {
		receipt.DirectoryLease.CloseAttempted = true
		receipt.DirectoryLease.CloseError = lease.Close()
	}
	if err := lifecycle.checkFresh(root); err != nil {
		closeLease()
		return DB{}, receipt, err
	}

	adapter, err := lifecycle.openBootstrap(root)
	if err != nil {
		closeLease()
		return DB{}, receipt, err
	}
	if nilCreateBootstrapDirectory(adapter) {
		closeLease()
		return DB{}, receipt, errLockedCreateLifecycleInvalid
	}
	receipt.BootstrapAdapter.Acquired = true
	bootstrapReceipt, publishErr := lifecycle.publish(adapter, limits.Manifest.MaxRecordBytes, limits.Manifest.MaxFieldBytes)
	receipt.Bootstrap = bootstrapReceipt
	receipt.BootstrapAdapter.CloseAttempted = true
	receipt.BootstrapAdapter.CloseError = adapter.Close()
	if publishErr != nil {
		closeLease()
		return DB{}, receipt, publishErr
	}
	if receipt.BootstrapAdapter.CloseError != nil {
		closeLease()
		return DB{}, receipt, receipt.BootstrapAdapter.CloseError
	}

	rotation, rotationErr := lifecycle.openRotation(root)
	if rotationErr == nil && nilRotationDirectory(rotation) {
		closeLease()
		return DB{}, receipt, errLockedCreateLifecycleInvalid
	}
	if !nilRotationDirectory(rotation) {
		receipt.RotationAdapter.Acquired = true
	}
	receipt.OpenAttempted = true
	db, recovery, openErr := lifecycle.openRoot(root, limits)
	receipt.Recovery = recovery
	if openErr != nil {
		if receipt.RotationAdapter.Acquired {
			receipt.RotationAdapter.CloseAttempted = true
			receipt.RotationAdapter.CloseError = rotation.Close()
		}
		closeLease()
		return DB{}, receipt, openErr
	}
	if db.state == nil {
		if receipt.RotationAdapter.Acquired {
			receipt.RotationAdapter.CloseAttempted = true
			receipt.RotationAdapter.CloseError = rotation.Close()
		}
		closeLease()
		return DB{}, receipt, errLockedCreateLifecycleInvalid
	}
	receipt.DirectoryLease.Transferred = true
	db.state.directoryLease = lease
	if receipt.RotationAdapter.Acquired {
		receipt.RotationAdapter.Transferred = true
		db.state.rotationDir = rotation
	}
	db.state.rotationErr = rotationErr
	if ownedRoot, rootErr := lifecycle.openFlushRoot(root); rootErr != nil {
		db.state.flushUnavailable = rootErr
	} else {
		db.state.flushRoot = ownedRoot
	}
	return db, receipt, nil
}

func nilCreateBootstrapDirectory(directory createBootstrapDirectory) bool {
	return nilDynamicResource(directory)
}

func nilRotationDirectory(directory rotationDirectory) bool {
	return nilDynamicResource(directory)
}

func nilDynamicResource(resource any) bool {
	if resource == nil {
		return true
	}
	value := reflect.ValueOf(resource)
	switch value.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return value.IsNil()
	default:
		return false
	}
}
