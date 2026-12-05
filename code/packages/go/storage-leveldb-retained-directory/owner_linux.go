//go:build linux

package storageleveldbretaineddirectory

import (
	"io/fs"
	"os"
)

// Open clones the borrowed root and retains a descriptor for that same
// directory object. The borrower may close or rename its root afterward.
func Open(root *os.Root) (*Directory, error) {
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
	return &Directory{root: owned, dir: dir}, nil
}

// CreateExclusive atomically creates one single basename below the retained
// root. It never replaces or follows an existing final symlink. The returned
// file descriptor belongs to the caller, including when that caller later
// closes this Directory.
func (directory *Directory) CreateExclusive(name string, perm fs.FileMode) (*os.File, error) {
	if !validBasename(name) {
		return nil, ErrInvalidBasename
	}
	if directory == nil {
		return nil, fs.ErrClosed
	}
	directory.mu.Lock()
	defer directory.mu.Unlock()
	if directory.closed || directory.root == nil || directory.dir == nil {
		return nil, fs.ErrClosed
	}
	file, err := directory.root.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_RDWR, perm)
	if err != nil {
		return nil, err
	}
	return file, nil
}

// Sync records namespace changes in the retained directory identity.
func (directory *Directory) Sync() error {
	if directory == nil {
		return fs.ErrClosed
	}
	directory.mu.Lock()
	defer directory.mu.Unlock()
	if directory.closed || directory.root == nil || directory.dir == nil {
		return fs.ErrClosed
	}
	return directory.dir.Sync()
}

// Close attempts both descriptor closes, returns the first error, and is
// idempotent. Files previously returned by CreateExclusive remain caller-owned.
func (directory *Directory) Close() error {
	if directory == nil {
		return nil
	}
	directory.mu.Lock()
	defer directory.mu.Unlock()
	if directory.closed {
		return directory.closeErr
	}
	directory.closed = true
	if directory.dir != nil {
		if err := directory.dir.Close(); err != nil {
			directory.closeErr = err
		}
	}
	if directory.root != nil {
		if err := directory.root.Close(); directory.closeErr == nil {
			directory.closeErr = err
		}
	}
	return directory.closeErr
}
