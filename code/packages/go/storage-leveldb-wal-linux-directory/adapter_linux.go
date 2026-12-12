//go:build linux

package storageleveldbwallinuxdirectory

import (
	"io/fs"
	"os"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
)

// Open clones the borrowed root and retains a directory handle to that exact
// identity. The borrower may close or rename its root afterward. The caller
// must retain the LevelDB directory lease for the adapter's lifetime.
func Open(root *os.Root) (*Adapter, error) {
	if root == nil {
		return nil, ErrNilRoot
	}
	directory, err := storageleveldbretaineddirectory.Open(root)
	if err != nil {
		return nil, err
	}
	return &Adapter{directory: directory}, nil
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
	file, err := adapter.directory.CreateExclusive(name, 0o600)
	if err != nil {
		return nil, err
	}
	return file, nil
}

// RemoveWAL removes one exact observed positive WAL basename through the
// retained directory identity. Unlike CreateExclusive, it accepts parsed WAL
// aliases and preserves their spelling. It returns the lower unlink error
// unchanged and does not sync; the caller performs the directory barrier after
// the complete removal pass.
func (adapter *Adapter) RemoveWAL(name string) error {
	if !positiveWAL(name) {
		return ErrInvalidName
	}
	return adapter.removeObservedWAL(name)
}

// RemoveObservedWAL removes one exact observed .log basename, including a
// parsed zero-number WAL, through the retained directory identity. It accepts
// noncanonical aliases and preserves their spelling. It returns lower unlink
// errors unchanged and does not sync; the caller performs the directory
// barrier after the complete pass.
func (adapter *Adapter) RemoveObservedWAL(name string) error {
	if !observedWAL(name) {
		return ErrInvalidName
	}
	return adapter.removeObservedWAL(name)
}

func (adapter *Adapter) removeObservedWAL(name string) error {
	if adapter == nil {
		return fs.ErrClosed
	}
	adapter.mu.Lock()
	defer adapter.mu.Unlock()
	if err := adapter.checkOpen(); err != nil {
		return err
	}
	return adapter.directory.UnlinkRegular(name)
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
	return adapter.directory.Sync()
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
	if adapter.directory != nil {
		adapter.closeErr = adapter.directory.Close()
	}
	return adapter.closeErr
}

func (adapter *Adapter) checkOpen() error {
	if adapter == nil || adapter.closed || adapter.directory == nil {
		return fs.ErrClosed
	}
	return nil
}

func positiveWAL(name string) bool {
	file, valid := parseObservedWAL(name)
	return valid && file.Number != 0
}

func observedWAL(name string) bool {
	_, valid := parseObservedWAL(name)
	return valid
}

func parseObservedWAL(name string) (storageleveldbfilename.File, bool) {
	file, err := storageleveldbfilename.Parse(name)
	if err != nil || file.Kind != storageleveldbfilename.Log {
		return storageleveldbfilename.File{}, false
	}
	return file, true
}

func canonicalWAL(name string) bool {
	file, valid := parseObservedWAL(name)
	if !valid || file.Number == 0 {
		return false
	}
	canonical, err := storageleveldbfilename.Format(file)
	return err == nil && canonical == name
}
