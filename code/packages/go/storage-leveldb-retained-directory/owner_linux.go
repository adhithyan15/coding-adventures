//go:build linux

package storageleveldbretaineddirectory

import (
	"io/fs"
	"os"
	"syscall"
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

// OpenRegular opens an existing regular single-basename entry without
// following a final symlink. It uses the retained directory descriptor and
// serializes the open with Close. The returned descriptor belongs to the
// caller and remains open after Directory.Close.
func (directory *Directory) OpenRegular(name string, mode OpenMode) (*os.File, error) {
	if mode != ReadOnly && mode != ReadWrite {
		return nil, ErrInvalidOpenMode
	}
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
	flags := syscall.O_CLOEXEC | syscall.O_NOFOLLOW | syscall.O_NONBLOCK
	if mode == ReadOnly {
		flags |= syscall.O_RDONLY
	} else {
		flags |= syscall.O_RDWR
	}
	fd, err := syscall.Openat(int(directory.dir.Fd()), name, flags, 0)
	if err != nil {
		return nil, err
	}
	var info syscall.Stat_t
	if err := syscall.Fstat(fd, &info); err != nil {
		_ = syscall.Close(fd)
		return nil, err
	}
	if info.Mode&syscall.S_IFMT != syscall.S_IFREG {
		_ = syscall.Close(fd)
		return nil, ErrNotRegular
	}
	return os.NewFile(uintptr(fd), name), nil
}

// UnlinkRegular removes one existing regular single-basename entry from the
// retained directory identity. It classifies the final entry with Lstat, then
// unlinks through the retained directory descriptor without following a final
// symlink. The caller must hold the cooperating-owner lease; this method does
// not atomically bind the Lstat result to the unlink against noncooperating
// namespace replacement. It does not sync the directory.
func (directory *Directory) UnlinkRegular(name string) error {
	if !validBasename(name) {
		return ErrInvalidBasename
	}
	if directory == nil {
		return fs.ErrClosed
	}
	directory.mu.Lock()
	defer directory.mu.Unlock()
	if directory.closed || directory.root == nil || directory.dir == nil {
		return fs.ErrClosed
	}
	info, err := directory.root.Lstat(name)
	if err != nil {
		return err
	}
	if !info.Mode().IsRegular() {
		return ErrNotRegular
	}
	return syscall.Unlinkat(int(directory.dir.Fd()), name)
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
