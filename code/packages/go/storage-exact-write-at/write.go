// Package storageexactwriteat provides a checked single-call WriterAt
// operation for one complete byte range.
package storageexactwriteat

import (
	"errors"
	"io"
	"math"
)

var (
	ErrNilWriter        = errors.New("exact write at: writer is nil")
	ErrNegativeOffset   = errors.New("exact write at: offset is negative")
	ErrOffsetOverflow   = errors.New("exact write at: exclusive end exceeds signed offset range")
	ErrInvalidWriteSize = errors.New("exact write at: writer returned an invalid byte count")
	ErrShortWrite       = errors.New("exact write at: writer returned a short write without an error")
)

// Write writes source at offset with exactly one WriterAt call after validating
// the full signed byte range. It borrows source only for the call and retains
// no bytes. A typed nil writer is invoked according to its method behavior.
func Write(writer io.WriterAt, source []byte, offset int64) error {
	if writer == nil {
		return ErrNilWriter
	}
	if offset < 0 {
		return ErrNegativeOffset
	}
	if int64(len(source)) > math.MaxInt64-offset {
		return ErrOffsetOverflow
	}
	if len(source) == 0 {
		return nil
	}

	n, err := writer.WriteAt(source, offset)
	if n < 0 || n > len(source) {
		return ErrInvalidWriteSize
	}
	if err != nil {
		return err
	}
	if n != len(source) {
		return ErrShortWrite
	}
	return nil
}
