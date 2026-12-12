// Package storageleveldbmanifestopen opens the exact CURRENT-selected
// LevelDB manifest basename from a caller-held directory filesystem.
package storageleveldbmanifestopen

import (
	"errors"
	"io"
	"io/fs"
	"sync"

	storageleveldbcurrentpointer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer"
	storageleveldbcurrentread "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-read"
)

var (
	ErrNilDirectory            = errors.New("LevelDB manifest open: nil directory")
	ErrNilCurrentFile          = errors.New("LevelDB manifest open: nil CURRENT file")
	ErrNilCurrentFileInfo      = errors.New("LevelDB manifest open: nil CURRENT file info")
	ErrCurrentNotRegular       = errors.New("LevelDB manifest open: CURRENT is not regular")
	ErrCurrentMissingReaderAt  = errors.New("LevelDB manifest open: CURRENT lacks ReaderAt")
	ErrNilManifestFile         = errors.New("LevelDB manifest open: nil manifest file")
	ErrNilManifestFileInfo     = errors.New("LevelDB manifest open: nil manifest file info")
	ErrManifestNotRegular      = errors.New("LevelDB manifest open: manifest is not regular")
	ErrManifestMissingReaderAt = errors.New("LevelDB manifest open: manifest lacks ReaderAt")
	ErrNegativeManifestSize    = errors.New("LevelDB manifest open: negative manifest size")
)

type manifestState struct {
	pointer  storageleveldbcurrentpointer.Pointer
	size     int64
	reader   io.ReaderAt
	closer   io.Closer
	mu       sync.Mutex
	closed   bool
	once     sync.Once
	closeErr error
}

// Manifest is the held, exact descriptor file view selected by CURRENT.
// Copies share close ownership. The owner closes only after concurrent reads
// have completed.
type Manifest struct {
	state *manifestState
}

// Open reads CURRENT and then opens only the exact descriptor basename it
// names. The caller keeps the directory usable during Open and supplies a
// stable selected file view afterward.
func Open(directory fs.FS) (*Manifest, error) {
	if directory == nil {
		return nil, ErrNilDirectory
	}
	current, err := directory.Open("CURRENT")
	if err != nil {
		return nil, err
	}
	if current == nil {
		return nil, ErrNilCurrentFile
	}
	pointer, currentErr := readCurrent(current)
	closeErr := current.Close()
	if currentErr != nil {
		return nil, currentErr
	}
	if closeErr != nil {
		return nil, closeErr
	}

	file, err := directory.Open(pointer.Name)
	if err != nil {
		return nil, err
	}
	if file == nil {
		return nil, ErrNilManifestFile
	}
	info, primaryErr := file.Stat()
	if primaryErr == nil {
		if info == nil {
			primaryErr = ErrNilManifestFileInfo
		} else if !info.Mode().IsRegular() {
			primaryErr = ErrManifestNotRegular
		}
	}
	var reader io.ReaderAt
	if primaryErr == nil {
		var ok bool
		reader, ok = file.(io.ReaderAt)
		if !ok {
			primaryErr = ErrManifestMissingReaderAt
		}
	}
	var size int64
	if primaryErr == nil {
		size = info.Size()
		if size < 0 {
			primaryErr = ErrNegativeManifestSize
		}
	}
	if primaryErr != nil {
		_ = file.Close()
		return nil, primaryErr
	}
	return &Manifest{state: &manifestState{
		pointer: pointer,
		size:    size,
		reader:  reader,
		closer:  file,
	}}, nil
}

func readCurrent(file fs.File) (storageleveldbcurrentpointer.Pointer, error) {
	info, err := file.Stat()
	if err != nil {
		return storageleveldbcurrentpointer.Pointer{}, err
	}
	if info == nil {
		return storageleveldbcurrentpointer.Pointer{}, ErrNilCurrentFileInfo
	}
	if !info.Mode().IsRegular() {
		return storageleveldbcurrentpointer.Pointer{}, ErrCurrentNotRegular
	}
	reader, ok := file.(io.ReaderAt)
	if !ok {
		return storageleveldbcurrentpointer.Pointer{}, ErrCurrentMissingReaderAt
	}
	return storageleveldbcurrentread.Read(reader, info.Size())
}

// Pointer returns the admitted CURRENT contents, including its exact name.
// It remains available after Close.
func (manifest *Manifest) Pointer() storageleveldbcurrentpointer.Pointer {
	if manifest == nil || manifest.state == nil {
		return storageleveldbcurrentpointer.Pointer{}
	}
	return manifest.state.pointer
}

// Size returns the admitted manifest extent, including after Close.
func (manifest *Manifest) Size() int64 {
	if manifest == nil || manifest.state == nil {
		return 0
	}
	return manifest.state.size
}

// ReadAt delegates one request to the held manifest file. It does not impose
// manifest extent rules, which belong to the checked replay reader.
func (manifest *Manifest) ReadAt(destination []byte, offset int64) (int, error) {
	if manifest == nil || manifest.state == nil {
		return 0, fs.ErrClosed
	}
	state := manifest.state
	state.mu.Lock()
	if state.closed {
		state.mu.Unlock()
		return 0, fs.ErrClosed
	}
	reader := state.reader
	state.mu.Unlock()
	return reader.ReadAt(destination, offset)
}

// Close marks the manifest view closed before releasing its file. Repeated
// calls return the first close result. A nil or zero Manifest closes cleanly.
func (manifest *Manifest) Close() error {
	if manifest == nil || manifest.state == nil {
		return nil
	}
	state := manifest.state
	state.once.Do(func() {
		state.mu.Lock()
		state.closed = true
		closer := state.closer
		state.mu.Unlock()
		state.closeErr = closer.Close()
	})
	return state.closeErr
}
