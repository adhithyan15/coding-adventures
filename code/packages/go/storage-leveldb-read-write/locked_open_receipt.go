package storageleveldbreadwrite

import (
	"errors"
	"io"
	"os"
	"reflect"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbwallinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-linux-directory"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
)

var errLockedOpenLeaseMissing = errors.New("LevelDB locked open: lifecycle returned no lease")

// LockedOpenResourceReceipt reports one resource's outer helper ownership and
// Close call. A nil error is the method's returned acknowledgement only.
type LockedOpenResourceReceipt struct {
	Acquired       bool
	Transferred    bool
	CloseAttempted bool
	CloseError     error
}

// LockedOpenReceipt preserves the WAL receipt and the helper-owned cleanup
// attempts performed before return.
type LockedOpenReceipt struct {
	Recovery        storageleveldbwaltailrestore.Receipt
	RotationAdapter LockedOpenResourceReceipt
	DirectoryLease  LockedOpenResourceReceipt
}

type lockedOpenLifecycle struct {
	acquireLease func(*os.Root) (io.Closer, error)
	openRotation func(*os.Root) (rotationDirectory, error)
}

func productionLockedOpenLifecycle() lockedOpenLifecycle {
	return lockedOpenLifecycle{
		acquireLease: func(root *os.Root) (io.Closer, error) {
			lease, err := storageleveldbdirectorylock.Acquire(root)
			if err != nil {
				return nil, err
			}
			return lease, nil
		},
		openRotation: func(root *os.Root) (rotationDirectory, error) {
			adapter, err := storageleveldbwallinuxdirectory.Open(root)
			if adapter == nil {
				return nil, err
			}
			return adapter, err
		},
	}
}

func nilCloser(closer io.Closer) bool {
	if closer == nil {
		return true
	}
	if lease, ok := closer.(storageleveldbdirectorylock.Lease); ok && reflect.ValueOf(lease).IsZero() {
		return true
	}
	value := reflect.ValueOf(closer)
	switch value.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return value.IsNil()
	default:
		return false
	}
}
