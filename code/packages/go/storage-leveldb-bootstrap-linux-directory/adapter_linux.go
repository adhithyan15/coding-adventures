//go:build linux

// Package storageleveldbbootstraplinuxdirectory adapts one held Linux
// directory identity to the generic LevelDB bootstrap publisher.
package storageleveldbbootstraplinuxdirectory

import (
	"io/fs"
	"os"

	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbbootstrappublish "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish"
	"golang.org/x/sys/unix"
)

// Open borrows root only long enough to acquire independent ownership of its
// directory identity. The returned adapter remains attached to that identity
// after root closes or the path is renamed.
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

// Lstat checks the exact conventional bootstrap names without following a
// symlink at the final component.
func (adapter *Adapter) Lstat(name string) (fs.FileInfo, error) {
	if !knownName(name) {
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
	return adapter.root.Lstat(name)
}

// OpenExisting opens one permitted existing regular file read-write without
// following a final symlink. It checks the entry's device and inode before and
// after open against the returned descriptor, then returns that same handle
// for subsequent exact reads, suffix writes, sync, and close.
func (adapter *Adapter) OpenExisting(name string) (*os.File, error) {
	if !knownName(name) {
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
	descriptor := int(adapter.dir.Fd())
	var before unix.Stat_t
	if err := unix.Fstatat(descriptor, name, &before, unix.AT_SYMLINK_NOFOLLOW); err != nil {
		return nil, err
	}
	if !regular(&before) {
		return nil, ErrNotRegular
	}
	fd, err := unix.Openat(descriptor, name, unix.O_RDWR|unix.O_CLOEXEC|unix.O_NOFOLLOW|unix.O_NONBLOCK, 0)
	if err != nil {
		return nil, err
	}
	var opened unix.Stat_t
	if err := unix.Fstat(fd, &opened); err != nil {
		return nil, closeFD(fd, err)
	}
	if !regular(&opened) {
		return nil, closeFD(fd, ErrNotRegular)
	}
	if !sameIdentity(&before, &opened) {
		return nil, closeFD(fd, ErrEntryChanged)
	}
	var after unix.Stat_t
	if err := unix.Fstatat(descriptor, name, &after, unix.AT_SYMLINK_NOFOLLOW); err != nil {
		return nil, closeFD(fd, err)
	}
	if !regular(&after) {
		return nil, closeFD(fd, ErrNotRegular)
	}
	if !sameIdentity(&opened, &after) {
		return nil, closeFD(fd, ErrEntryChanged)
	}
	return os.NewFile(uintptr(fd), name), nil
}

// CreateExclusive opens one permitted new file with O_EXCL and O_CREATE.
func (adapter *Adapter) CreateExclusive(name string, perm fs.FileMode) (storageleveldbbootstrappublish.File, error) {
	if !creatableName(name) {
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
	file, err := adapter.root.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_RDWR, perm)
	if err != nil {
		return nil, err
	}
	return file, nil
}

// OpenExclusive creates one permitted new regular file and returns its
// read-write descriptor for a future exact-write executor.
func (adapter *Adapter) OpenExclusive(name string, perm fs.FileMode) (*os.File, error) {
	if !creatableName(name) {
		return nil, ErrInvalidName
	}
	if perm&^fs.ModePerm != 0 {
		return nil, fs.ErrInvalid
	}
	if adapter == nil {
		return nil, fs.ErrClosed
	}
	adapter.mu.Lock()
	defer adapter.mu.Unlock()
	if err := adapter.checkOpen(); err != nil {
		return nil, err
	}
	return adapter.openExclusiveLocked(name, perm)
}

// PublishNoReplace atomically renames the sole permitted staging entry to
// CURRENT without replacing any existing file, directory, or symlink.
func (adapter *Adapter) PublishNoReplace(source, destination string) error {
	if source != storageleveldbbootstrappublish.CurrentTempName || destination != storageleveldbbootstrapplan.CurrentName {
		return ErrInvalidName
	}
	if adapter == nil {
		return fs.ErrClosed
	}
	adapter.mu.Lock()
	defer adapter.mu.Unlock()
	if err := adapter.checkOpen(); err != nil {
		return err
	}
	descriptor := int(adapter.dir.Fd())
	return unix.Renameat2(descriptor, source, descriptor, destination, unix.RENAME_NOREPLACE)
}

// Sync durably records namespace changes in this held directory identity.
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

// Close releases the held directory descriptor and independent root once.
// Both close operations are attempted; the first error is memoized.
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

func knownName(name string) bool {
	switch name {
	case storageleveldbbootstrapplan.CurrentName, storageleveldbbootstrapplan.ManifestName, storageleveldbbootstrapplan.WALName, storageleveldbbootstrappublish.CurrentTempName:
		return true
	default:
		return false
	}
}

func creatableName(name string) bool {
	return name == storageleveldbbootstrapplan.ManifestName || name == storageleveldbbootstrapplan.WALName || name == storageleveldbbootstrappublish.CurrentTempName
}

func (adapter *Adapter) openExclusiveLocked(name string, perm fs.FileMode) (*os.File, error) {
	fd, err := unix.Openat(int(adapter.dir.Fd()), name, unix.O_CREAT|unix.O_EXCL|unix.O_RDWR|unix.O_CLOEXEC|unix.O_NOFOLLOW, uint32(perm.Perm()))
	if err != nil {
		return nil, err
	}
	return os.NewFile(uintptr(fd), name), nil
}

func regular(stat *unix.Stat_t) bool {
	return stat != nil && stat.Mode&unix.S_IFMT == unix.S_IFREG
}

func sameIdentity(left, right *unix.Stat_t) bool {
	return left != nil && right != nil && left.Dev == right.Dev && left.Ino == right.Ino
}

func closeFD(fd int, first error) error {
	if err := unix.Close(fd); first == nil {
		return err
	}
	return first
}
