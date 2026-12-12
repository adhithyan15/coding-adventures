// Package storageleveldbdatafileopen holds one exact LevelDB WAL or table file
// selected from a caller-owned filesystem.
package storageleveldbdatafileopen

import (
	"errors"
	"io"
	"io/fs"
	"reflect"
	"sync"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
)

var (
	ErrNilDirectory     = errors.New("LevelDB data file: nil directory")
	ErrIdentityMismatch = errors.New("LevelDB data file: requested identity does not match basename")
	ErrNilFile          = errors.New("LevelDB data file: nil opened file")
	ErrNilFileInfo      = errors.New("LevelDB data file: nil file info")
	ErrNotRegular       = errors.New("LevelDB data file: opened object is not regular")
	ErrMissingReaderAt  = errors.New("LevelDB data file: opened file does not support ReaderAt")
	ErrNegativeFileSize = errors.New("LevelDB data file: negative file size")
)

type fileState struct {
	mu       sync.RWMutex
	closed   bool
	reader   io.ReaderAt
	closer   io.Closer
	name     string
	size     int64
	closeOne sync.Once
	closeErr error
}

// File is a held exact file identity. Copies share one read and close owner.
// File contents must remain stable while it is in use.
type File struct {
	state *fileState
}

// Open validates the basename and requested identity before using directory.
// It then opens that exact spelling once and admits its held regular file using
// one Stat call. The directory remains borrowed; the returned File owns the
// opened file until Close.
//
// Error order is nil directory, filename parse, identity mismatch, directory
// Open, Stat, nil file info, regular-file check, ReaderAt support, and size.
func Open(directory fs.FS, name string, kind storageleveldbfilename.Kind, number uint64) (*File, error) {
	if absent(directory) {
		return nil, ErrNilDirectory
	}

	parsed, err := storageleveldbfilename.Parse(name)
	if err != nil {
		return nil, err
	}
	if (kind != storageleveldbfilename.Log && kind != storageleveldbfilename.Table) ||
		number == 0 || parsed.Kind != kind || parsed.Number != number {
		return nil, ErrIdentityMismatch
	}

	opened, err := directory.Open(name)
	if err != nil {
		if !absent(opened) {
			_ = opened.Close()
		}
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
	reader, ok := opened.(io.ReaderAt)
	if !ok || absent(reader) {
		return nil, closeAfterRefusal(opened, ErrMissingReaderAt)
	}
	size := info.Size()
	if size < 0 {
		return nil, closeAfterRefusal(opened, ErrNegativeFileSize)
	}

	state := &fileState{
		reader: reader,
		closer: opened,
		name:   name,
		size:   size,
	}
	return &File{state: state}, nil
}

func closeAfterRefusal(file fs.File, first error) error {
	_ = file.Close()
	return first
}

// Name returns the admitted basename, including after Close. A nil or zero
// File returns the empty string.
func (file *File) Name() string {
	if file == nil || file.state == nil {
		return ""
	}
	return file.state.name
}

// Size returns the size observed during Open, including after Close. A nil or
// zero File returns zero.
func (file *File) Size() int64 {
	if file == nil || file.state == nil {
		return 0
	}
	return file.state.size
}

// ReadAt delegates to the held file while it is open. Close prevents new reads
// and waits for reads already in progress. Nil and zero File values return
// fs.ErrClosed.
func (file *File) ReadAt(destination []byte, offset int64) (int, error) {
	if file == nil || file.state == nil {
		return 0, fs.ErrClosed
	}
	state := file.state
	state.mu.RLock()
	if state.closed {
		state.mu.RUnlock()
		return 0, fs.ErrClosed
	}
	reader := state.reader
	defer state.mu.RUnlock()
	n, err := reader.ReadAt(destination, offset)
	return n, err
}

// Close prevents new reads, waits for active reads, then closes the held file
// exactly once. All File copies and repeated Close calls share the first close
// result. Nil and zero File values close cleanly.
func (file *File) Close() error {
	if file == nil || file.state == nil {
		return nil
	}
	state := file.state
	state.closeOne.Do(func() {
		state.mu.Lock()
		state.closed = true
		closer := state.closer
		state.mu.Unlock()
		state.closeErr = closer.Close()
	})
	return state.closeErr
}

// A nil pointer inside an interface is an absent file object. Nil maps and
// slices remain valid fs.FS implementations, including an empty MapFS.
func absent(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	return reflected.Kind() == reflect.Ptr && reflected.IsNil()
}
