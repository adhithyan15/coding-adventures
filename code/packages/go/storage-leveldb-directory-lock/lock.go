// Package storageleveldbdirectorylock holds one kernel-backed lease for an
// existing LevelDB directory's stable LOCK file identity.
package storageleveldbdirectorylock

import (
	"errors"
	"fmt"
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
	file *os.File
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
	if root == nil {
		return Lease{}, ErrNilRoot
	}
	return acquirePlatform(root)
}

// Close releases the descriptor and therefore its kernel lock exactly once.
// It is safe to call on a zero Lease or on copies of one acquired Lease.
func (lease Lease) Close() error {
	if lease.state == nil {
		return nil
	}
	lease.state.once.Do(func() { lease.state.err = lease.state.file.Close() })
	return lease.state.err
}
