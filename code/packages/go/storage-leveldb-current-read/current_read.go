// Package storageleveldbcurrentread reads one bounded LevelDB CURRENT view
// from an already-open ReaderAt.
package storageleveldbcurrentread

import (
	"errors"
	"io"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldbcurrentpointer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer"
)

var ErrNegativeFileSize = errors.New("LevelDB CURRENT read: negative file size")

// Read observes a stable declared CURRENT file view at offset zero. The caller
// must keep the opened view stable for the duration of the call.
func Read(reader io.ReaderAt, fileSize int64) (storageleveldbcurrentpointer.Pointer, error) {
	if reader == nil {
		return storageleveldbcurrentpointer.Pointer{}, storageexactreadat.ErrNilReader
	}
	if fileSize < 0 {
		return storageleveldbcurrentpointer.Pointer{}, ErrNegativeFileSize
	}
	if fileSize > storageleveldbcurrentpointer.MaxPointerBytes {
		return storageleveldbcurrentpointer.Pointer{}, storageleveldbcurrentpointer.ErrTooLarge
	}
	if fileSize == 0 {
		return storageleveldbcurrentpointer.Decode(nil)
	}

	view := make([]byte, int(fileSize))
	if err := storageexactreadat.Read(reader, view, 0); err != nil {
		return storageleveldbcurrentpointer.Pointer{}, err
	}
	return storageleveldbcurrentpointer.Decode(view)
}
