//go:build linux

package storageleveldbwallinuxdirectory

import (
	"io/fs"
	"os"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
)

// Open clones the borrowed root and retains a directory handle to that exact
// identity. The borrower may close or rename its root afterward. The caller
// must retain the LevelDB directory lease for the adapter's lifetime.
func Open(root *os.Root) (*Adapter, error) {
	if root == nil {
		return nil, ErrNilRoot
	}
	owned, err := root.OpenRoot(".")
	if err != nil {
		return nil, err
	}
	dir, err := owned.Open(".")
	if err != nil {
		_ = owned.Close()
		return nil, err
	}
	return &Adapter{root: owned, dir: dir}, nil
}

// CreateExclusive accepts only the exact canonical spelling of a positive
// numbered WAL. Its successful dynamic handle is *os.File, returned through
// the preparation callback interface for later writer transfer.
func (adapter *Adapter) CreateExclusive(name string) (storageleveldbwalprepare.File, error) {
	if !canonicalWAL(name) {
		return nil, ErrInvalidName
	}
	if adapter == nil {
		return nil, fs.ErrClosed
	}
	adapter.mu.Lock()
	defer adapter.mu.Unlock()
	if err := adapter.checkOpen(); err != nil {
		return nil, err
	}
	file, err := adapter.root.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_RDWR, 0o600)
	if err != nil {
		return nil, err
	}
	return file, nil
}

// Sync durably records directory namespace changes in the retained identity.
func (adapter *Adapter) Sync() error {
	if adapter == nil {
		return fs.ErrClosed
	}
	adapter.mu.Lock()
	defer adapter.mu.Unlock()
	if err := adapter.checkOpen(); err != nil {
		return err
	}
	return adapter.dir.Sync()
}

// Close releases both held directory handles, attempts both closes, and
// memoizes the first error. Files returned by CreateExclusive belong to the
// caller and are not closed here.
func (adapter *Adapter) Close() error {
	if adapter == nil {
		return nil
	}
	adapter.mu.Lock()
	defer adapter.mu.Unlock()
	if adapter.closed {
		return adapter.closeErr
	}
	adapter.closed = true
	if adapter.dir != nil {
		if err := adapter.dir.Close(); err != nil {
			adapter.closeErr = err
		}
	}
	if adapter.root != nil {
		if err := adapter.root.Close(); adapter.closeErr == nil {
			adapter.closeErr = err
		}
	}
	return adapter.closeErr
}

func (adapter *Adapter) checkOpen() error {
	if adapter == nil || adapter.closed || adapter.root == nil || adapter.dir == nil {
		return fs.ErrClosed
	}
	return nil
}

func canonicalWAL(name string) bool {
	file, err := storageleveldbfilename.Parse(name)
	if err != nil || file.Kind != storageleveldbfilename.Log || file.Number == 0 {
		return false
	}
	canonical, err := storageleveldbfilename.Format(file)
	return err == nil && canonical == name
}
