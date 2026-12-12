// Package storageleveldbwritablewalopen holds one exact, caller-selected
// LevelDB WAL identity for checked read and write access.
package storageleveldbwritablewalopen

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"reflect"
	"sync"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
)

var (
	ErrNilRoot          = errors.New("LevelDB writable WAL: nil root")
	ErrNilOpenFunc      = errors.New("LevelDB writable WAL: nil open function")
	ErrIdentityMismatch = errors.New("LevelDB writable WAL: requested WAL identity does not match basename")
	ErrNilFile          = errors.New("LevelDB writable WAL: opener returned nil file")
	ErrNilFileInfo      = errors.New("LevelDB writable WAL: Stat returned nil file info")
	ErrNotRegular       = errors.New("LevelDB writable WAL: opened file is not regular")
	ErrNegativeFileSize = errors.New("LevelDB writable WAL: negative file size")
	ErrMissingReaderAt  = errors.New("LevelDB writable WAL: file does not support ReaderAt")
	ErrMissingWriterAt  = errors.New("LevelDB writable WAL: file does not support WriterAt")
	ErrMissingTruncate  = errors.New("LevelDB writable WAL: file does not support Truncate")
	ErrMissingSync      = errors.New("LevelDB writable WAL: file does not support Sync")
)

// Device is the complete set of operations retained from the one admitted
// descriptor. Methods remain borrowed from the caller-owned filesystem object.
type Device interface {
	io.ReaderAt
	io.WriterAt
	Truncate(int64) error
	Sync() error
}

// OpenFileFunc opens the exact basename once. The returned File retains that
// same object and never reopens the name. The callback must return an existing
// read/write descriptor that supports positional I/O; in particular it must
// not have O_APPEND set. This contract cannot be inferred from the function
// shape, so Open trusts the caller to provide it.
type OpenFileFunc func(name string) (fs.File, error)

type fileState struct {
	mu       sync.RWMutex
	closed   bool
	reader   io.ReaderAt
	writer   io.WriterAt
	truncate interface{ Truncate(int64) error }
	syncer   interface{ Sync() error }
	closer   fs.File
	name     string
	size     int64
	closeOne sync.Once
	closeErr error
}

// File is one admitted exact WAL basename and its held descriptor. Copies
// share the same I/O and close owner. The returned Size is the value captured
// at admission, not a live size after WriteAt or Truncate.
type File struct {
	state *fileState
}

// Open validates the exact name and positive WAL number before calling open.
// It accepts supported leading zeroes from the filename parser and passes the
// original spelling unchanged to the callback. After one successful open it
// makes one Stat call, then admits a regular nonnegative-size object with the
// ReaderAt, WriterAt, Truncate and Sync methods needed by the WAL owner.
// The filesystem and file contents are borrowed; callers provide exclusive
// identity/content ownership for the time they use the returned File.
func Open(name string, number uint64, open OpenFileFunc) (*File, error) {
	parsed, err := storageleveldbfilename.Parse(name)
	if err != nil {
		return nil, err
	}
	if number == 0 || parsed.Kind != storageleveldbfilename.Log || parsed.Number != number {
		return nil, ErrIdentityMismatch
	}
	if open == nil {
		return nil, ErrNilOpenFunc
	}

	opened, err := open(name)
	if err != nil {
		closeIfPresent(opened)
		return nil, err
	}
	if absent(opened) {
		return nil, ErrNilFile
	}

	info, err := opened.Stat()
	if err != nil {
		return nil, closeAfterRefusal(opened, err)
	}
	if absent(info) {
		return nil, closeAfterRefusal(opened, ErrNilFileInfo)
	}
	if !info.Mode().IsRegular() {
		return nil, closeAfterRefusal(opened, ErrNotRegular)
	}
	size := info.Size()
	if size < 0 {
		return nil, closeAfterRefusal(opened, ErrNegativeFileSize)
	}
	reader, ok := opened.(io.ReaderAt)
	if !ok || absent(reader) {
		return nil, closeAfterRefusal(opened, ErrMissingReaderAt)
	}
	writer, ok := opened.(io.WriterAt)
	if !ok || absent(writer) {
		return nil, closeAfterRefusal(opened, ErrMissingWriterAt)
	}
	truncater, ok := opened.(interface{ Truncate(int64) error })
	if !ok || absent(truncater) {
		return nil, closeAfterRefusal(opened, ErrMissingTruncate)
	}
	syncer, ok := opened.(interface{ Sync() error })
	if !ok || absent(syncer) {
		return nil, closeAfterRefusal(opened, ErrMissingSync)
	}

	return &File{state: &fileState{
		reader:   reader,
		writer:   writer,
		truncate: truncater,
		syncer:   syncer,
		closer:   opened,
		name:     name,
		size:     size,
	}}, nil
}

// OpenRoot opens the exact selected WAL spelling with read/write access. It
// does not create, append to, resize, or replace the basename.
func OpenRoot(root *os.Root, name string, number uint64) (*File, error) {
	if root == nil {
		return nil, ErrNilRoot
	}
	return Open(name, number, func(name string) (fs.File, error) {
		return root.OpenFile(name, os.O_RDWR, 0)
	})
}

// Name returns the admitted spelling, including after Close. Nil and zero
// File values return an empty string.
func (file *File) Name() string {
	if file == nil || file.state == nil {
		return ""
	}
	return file.state.name
}

// Size returns the regular-file size observed during admission. It is not
// updated by WriteAt or Truncate. Nil and zero File values return zero.
func (file *File) Size() int64 {
	if file == nil || file.state == nil {
		return 0
	}
	return file.state.size
}

// ReadAt delegates to the held descriptor. Close waits for in-flight calls
// and prevents new operations; nil and zero receivers return fs.ErrClosed.
func (file *File) ReadAt(destination []byte, offset int64) (int, error) {
	state, err := file.lockOperation()
	if err != nil {
		return 0, err
	}
	defer state.mu.RUnlock()
	return state.reader.ReadAt(destination, offset)
}

// WriteAt delegates to the held descriptor without changing the captured Size.
func (file *File) WriteAt(source []byte, offset int64) (int, error) {
	state, err := file.lockOperation()
	if err != nil {
		return 0, err
	}
	defer state.mu.RUnlock()
	return state.writer.WriteAt(source, offset)
}

// Truncate delegates to the held descriptor without changing the captured Size.
func (file *File) Truncate(size int64) error {
	state, err := file.lockOperation()
	if err != nil {
		return err
	}
	defer state.mu.RUnlock()
	return state.truncate.Truncate(size)
}

// Sync delegates to the held descriptor.
func (file *File) Sync() error {
	state, err := file.lockOperation()
	if err != nil {
		return err
	}
	defer state.mu.RUnlock()
	return state.syncer.Sync()
}

// Close closes the held descriptor exactly once and returns the first close
// result. Concurrent calls wait for the in-flight close. Nil and zero values
// close cleanly.
func (file *File) Close() error {
	if file == nil || file.state == nil {
		return nil
	}
	state := file.state
	state.closeOne.Do(func() {
		state.mu.Lock()
		state.closed = true
		// Holding the write lock drains every in-flight operation before
		// closing the borrowed descriptor, and prevents a new operation from
		// starting. Keep the lock through Close so descriptor use and close
		// cannot overlap even for unusual File implementations.
		state.closeErr = state.closer.Close()
		state.mu.Unlock()
	})
	return state.closeErr
}

func (file *File) lockOperation() (*fileState, error) {
	if file == nil || file.state == nil {
		return nil, fs.ErrClosed
	}
	state := file.state
	state.mu.RLock()
	if state.closed {
		state.mu.RUnlock()
		return nil, fs.ErrClosed
	}
	return state, nil
}

func closeAfterRefusal(file fs.File, first error) error {
	_ = file.Close()
	return first
}

func closeIfPresent(file fs.File) {
	if !absent(file) {
		_ = file.Close()
	}
}

func absent(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	switch reflected.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return reflected.IsNil()
	default:
		return false
	}
}

var _ Device = (*File)(nil)
