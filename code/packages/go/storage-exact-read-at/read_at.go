// Package storageexactreadat performs one exact, checked io.ReaderAt read into
// a caller-owned destination.
package storageexactreadat

import (
	"errors"
	"io"
	"math"
)

var (
	ErrNilReader       = errors.New("exact ReaderAt: reader is nil")
	ErrNegativeOffset  = errors.New("exact ReaderAt: offset is negative")
	ErrOffsetOverflow  = errors.New("exact ReaderAt: signed exclusive end overflows")
	ErrInvalidReadSize = errors.New("exact ReaderAt: reader reported an invalid byte count")
	ErrShortRead       = errors.New("exact ReaderAt: short read without an error")
)

// Read validates offset and the signed exclusive end, then performs at most
// one ReaderAt call into destination. Empty destinations at valid offsets do
// not call reader. A complete read accepts nil or the exact io.EOF sentinel.
// It retains no bytes; callers own destination even if ReaderAt changes it on
// an error.
func Read(reader io.ReaderAt, destination []byte, offset int64) error {
	if reader == nil {
		return ErrNilReader
	}
	if offset < 0 {
		return ErrNegativeOffset
	}
	if int64(len(destination)) > math.MaxInt64-offset {
		return ErrOffsetOverflow
	}
	if len(destination) == 0 {
		return nil
	}

	readBytes, readErr := reader.ReadAt(destination, offset)
	if readBytes < 0 || readBytes > len(destination) {
		return ErrInvalidReadSize
	}
	if readBytes < len(destination) {
		if readErr != nil {
			return readErr
		}
		return ErrShortRead
	}
	if readErr != nil && readErr != io.EOF {
		return readErr
	}
	return nil
}
