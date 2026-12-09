//go:build linux

package storageleveldbtablelinuxdirectory

import (
	"io/fs"
	"os"

	storageleveldbdurabletablewrite "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write"
	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
)

// Open clones the borrowed root and retains the same directory identity. The
// borrower may close or rename its root afterward.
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

// CreateExclusive accepts only a canonical positive `.ldb` basename. The
// returned *os.File transfers to the durable writer, which closes it.
func (adapter *Adapter) CreateExclusive(name string) (storageleveldbdurabletablewrite.File, error) {
	if !canonicalTable(name) {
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

// Sync persists namespace changes in the retained directory identity.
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

// Close releases the held directory handles and memoizes the first close error.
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

func canonicalTable(name string) bool {
	parsed, err := storageleveldbfilename.Parse(name)
	if err != nil || parsed.Kind != storageleveldbfilename.Table || parsed.Number == 0 {
		return false
	}
	canonical, err := storageleveldbfilename.Format(storageleveldbfilename.File{
		Kind:   storageleveldbfilename.Table,
		Number: parsed.Number,
	})
	return err == nil && canonical == name
}
