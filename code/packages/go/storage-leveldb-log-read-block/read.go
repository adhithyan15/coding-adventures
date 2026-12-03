// Package storageleveldblogreadblock opens one checked physical log block.
package storageleveldblogreadblock

import (
	"errors"
	"io"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldblogblockcursor "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

var (
	// ErrNegativeFileSize reports a negative observed file size.
	ErrNegativeFileSize = errors.New("LevelDB log block opener: negative file size")
	// ErrBlockPastEOF reports that a block begins beyond the observed file end.
	ErrBlockPastEOF = errors.New("LevelDB log block opener: block starts beyond file end")
)

// Open checks the observed file extent and reads at most one aligned physical
// block. The caller must keep the selected file view stable during the call.
// A block beginning exactly at fileSize returns an empty cursor without I/O.
func Open(reader io.ReaderAt, fileSize, blockStart int64) (storageleveldblogblockcursor.Cursor, error) {
	return open(reader, fileSize, blockStart, storageleveldblogblockcursor.New)
}

// OpenForReplay applies the same checked one-read file observation as Open,
// then returns a cursor using the LevelDB replay profile for raw frame types
// and short full-block trailers. Open retains its strict profile.
func OpenForReplay(reader io.ReaderAt, fileSize, blockStart int64) (storageleveldblogblockcursor.Cursor, error) {
	return open(reader, fileSize, blockStart, storageleveldblogblockcursor.NewForReplay)
}

func open(
	reader io.ReaderAt,
	fileSize, blockStart int64,
	newCursor func(int64, []byte) (storageleveldblogblockcursor.Cursor, error),
) (storageleveldblogblockcursor.Cursor, error) {
	if reader == nil {
		return storageleveldblogblockcursor.Cursor{}, storageexactreadat.ErrNilReader
	}
	if fileSize < 0 {
		return storageleveldblogblockcursor.Cursor{}, ErrNegativeFileSize
	}

	empty, err := newCursor(blockStart, nil)
	if err != nil {
		return storageleveldblogblockcursor.Cursor{}, err
	}
	if blockStart > fileSize {
		return storageleveldblogblockcursor.Cursor{}, ErrBlockPastEOF
	}
	if blockStart == fileSize {
		return empty, nil
	}

	remaining := fileSize - blockStart
	readLength := remaining
	if readLength > int64(storageleveldblogfragment.BlockBytes) {
		readLength = int64(storageleveldblogfragment.BlockBytes)
	}
	observed := make([]byte, int(readLength))
	if err := storageexactreadat.Read(reader, observed, blockStart); err != nil {
		return storageleveldblogblockcursor.Cursor{}, err
	}
	return newCursor(blockStart, observed)
}
