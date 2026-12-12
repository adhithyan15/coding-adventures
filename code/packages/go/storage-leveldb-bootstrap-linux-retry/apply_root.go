//go:build linux

// Package storageleveldbbootstraplinuxretry applies one checked bootstrap
// retry while holding the same Linux LevelDB directory lease used to capture
// its source snapshot.
package storageleveldbbootstraplinuxretry

import (
	"os"

	storageleveldbbootstraplinuxassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-assess"
	storageleveldbbootstraplinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-directory"
	storageleveldbbootstrapretryexecute "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-retry-execute"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
)

// ErrNilRoot is the directory lock package's sentinel for a missing root.
var ErrNilRoot = storageleveldbdirectorylock.ErrNilRoot

// ApplyRoot captures and applies one recognized bootstrap retry while keeping
// the same LevelDB directory lease held from namespace assessment through all
// file effects, then releases it before returning. It is implemented through
// ApplyRootWithSession and closes the returned session immediately.
//
// The caller must provide exclusive namespace ownership among noncooperating
// writers for the duration of this call. Cooperating LevelDB owners are
// excluded by the conventional LOCK lease.
func ApplyRoot(root *os.Root, maxManifestRecordBytes int, maxFieldBytes uint32) (storageleveldbbootstrapretryexecute.Receipt, error) {
	receipt, session, err := ApplyRootWithSession(root, maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		return receipt, err
	}
	return receipt, session.Close()
}

// ApplyRootWithSession captures and applies one recognized bootstrap retry,
// then returns the same assessment session with its LevelDB directory lease
// still held. The caller owns the returned session and must close it when its
// protected work is complete. On every failure the session is closed and the
// returned session pointer is nil. root is borrowed only long enough to clone
// its directory identity. This function does not open a database or transfer
// the lease to a database owner.
//
// The caller must provide exclusive namespace ownership among noncooperating
// writers for the duration of the call. Cooperating LevelDB owners are
// excluded by the conventional LOCK lease.
func ApplyRootWithSession(root *os.Root, maxManifestRecordBytes int, maxFieldBytes uint32) (storageleveldbbootstrapretryexecute.Receipt, *storageleveldbbootstraplinuxassess.Session, error) {
	var empty storageleveldbbootstrapretryexecute.Receipt
	if root == nil {
		return empty, nil, ErrNilRoot
	}
	owned, err := root.OpenRoot(".")
	if err != nil {
		return empty, nil, err
	}
	session, err := storageleveldbbootstraplinuxassess.Begin(owned, maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		return empty, nil, firstError(err, owned.Close())
	}
	adapter, err := storageleveldbbootstraplinuxdirectory.Open(owned)
	if err != nil {
		return empty, nil, closeResources(err, nil, owned, session)
	}
	snapshot, err := session.Snapshot()
	if err != nil {
		return empty, nil, closeResources(err, adapter, owned, session)
	}
	receipt, operationErr := storageleveldbbootstrapretryexecute.Apply(snapshot, maxManifestRecordBytes, maxFieldBytes, retryCallbacks{adapter: adapter})
	closeErr := closeAdapterRoot(operationErr, adapter, owned)
	if closeErr != nil {
		return receipt, nil, firstError(closeErr, session.Close())
	}
	return receipt, session, nil
}

type retryCallbacks struct {
	adapter *storageleveldbbootstraplinuxdirectory.Adapter
}

func (callbacks retryCallbacks) OpenExisting(name string) (storageleveldbbootstrapretryexecute.File, error) {
	file, err := callbacks.adapter.OpenExisting(name)
	if err != nil {
		return nil, err
	}
	return file, nil
}

func (callbacks retryCallbacks) CreateExclusive(name string, mode os.FileMode) (storageleveldbbootstrapretryexecute.File, error) {
	file, err := callbacks.adapter.OpenExclusive(name, mode)
	if err != nil {
		return nil, err
	}
	return file, nil
}

func (callbacks retryCallbacks) Sync() error {
	return callbacks.adapter.Sync()
}

func (callbacks retryCallbacks) PublishNoReplace(source, destination string) error {
	return callbacks.adapter.PublishNoReplace(source, destination)
}

func closeResources(first error, adapter *storageleveldbbootstraplinuxdirectory.Adapter, owned *os.Root, session *storageleveldbbootstraplinuxassess.Session) error {
	first = closeAdapterRoot(first, adapter, owned)
	if session != nil {
		first = firstError(first, session.Close())
	}
	return first
}

func closeAdapterRoot(first error, adapter *storageleveldbbootstraplinuxdirectory.Adapter, owned *os.Root) error {
	if adapter != nil {
		first = firstError(first, adapter.Close())
	}
	if owned != nil {
		first = firstError(first, owned.Close())
	}
	return first
}

func firstError(first, next error) error {
	if first != nil {
		return first
	}
	return next
}
