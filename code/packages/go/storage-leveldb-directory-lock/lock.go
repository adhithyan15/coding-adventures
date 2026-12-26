// Package storageleveldbdirectorylock holds one kernel-backed lease for an
// existing LevelDB directory's stable LOCK file identity.
package storageleveldbdirectorylock

import (
	"errors"
	"fmt"
	"io"
	"os"
	"sync"
)

var (
	// ErrNilRoot reports that Acquire received no caller-owned directory root.
	ErrNilRoot = errors.New("LevelDB directory lock: nil root")
	// ErrBusy reports that another independent open file description owns LOCK.
	ErrBusy = errors.New("LevelDB directory lock: already held")
	// ErrUnsupported reports that this platform has no supported OFD lock backend.
	ErrUnsupported = errors.New("LevelDB directory lock: platform unsupported")
	// ErrNotRegular reports that the existing LOCK entry is not a regular file.
	ErrNotRegular = errors.New("LevelDB directory lock: LOCK is not a regular file")
)

// BusyError distinguishes lock contention while preserving the operating
// system error returned by the nonblocking lock request.
type BusyError struct{ cause error }

func (err *BusyError) Error() string        { return fmt.Sprintf("%s: %v", ErrBusy, err.cause) }
func (err *BusyError) Unwrap() error        { return err.cause }
func (err *BusyError) Is(target error) bool { return target == ErrBusy }

type leaseState struct {
	file io.Closer
	once sync.Once
	err  error
}

// Lease owns the held LOCK descriptor. Copies share one close operation.
// The LOCK directory entry remains in place when the lease closes.
type Lease struct{ state *leaseState }

// Acquire opens exactly LOCK under root, requires a regular file, then obtains
// a nonblocking whole-file open-file-description write lock. The caller must
// keep the LOCK namespace stable for the lease lifetime: the kernel locks the
// opened file identity, not its directory entry. root is borrowed only here.
func Acquire(root *os.Root) (Lease, error) {
	lease, _, err := AcquireWithReceipt(root)
	return lease, err
}

// AcquisitionReceipt records handle acquisition, ownership transfer, and
// cleanup attempted before AcquireWithReceipt returns. CloseError is the
// exact error returned by one attempted Close; nil does not prove physical
// descriptor closure or lock release.
type AcquisitionReceipt struct {
	// HandleAcquired means the open operation returned a usable handle.
	HandleAcquired bool
	// LeaseTransferred means the returned Lease owns that same handle.
	LeaseTransferred bool
	// CloseAttempted means acquisition refused after opening and called Close once.
	CloseAttempted bool
	// CloseError is the exact error from the attempted pre-return Close.
	CloseError error
}

// AcquireWithReceipt opens exactly LOCK under root, requires a regular file,
// then obtains a nonblocking whole-file open-file-description write lock. The
// caller must keep the LOCK namespace stable for the lease lifetime: the
// kernel locks the opened file identity, not its directory entry. root is
// borrowed only here. A successful result transfers ownership of the opened
// handle to the returned Lease.
func AcquireWithReceipt(root *os.Root) (Lease, AcquisitionReceipt, error) {
	if root == nil {
		return Lease{}, AcquisitionReceipt{}, ErrNilRoot
	}
	return acquirePlatformWithReceipt(root)
}

// Close calls the owned descriptor's Close exactly once and memoizes its
// result. A nil result reports only the method acknowledgment; it cannot prove
// physical descriptor closure or kernel-lock release. It is safe to call on a
// zero Lease or on copies of one acquired Lease.
func (lease Lease) Close() error {
	if lease.state == nil {
		return nil
	}
	lease.state.once.Do(func() { lease.state.err = lease.state.file.Close() })
	return lease.state.err
}
