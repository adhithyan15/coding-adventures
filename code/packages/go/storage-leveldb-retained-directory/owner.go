// Package storageleveldbretaineddirectory retains one Linux directory identity
// for caller-scoped regular-file opens, exclusive basename creation, regular-file unlink,
// and directory sync.
package storageleveldbretaineddirectory

import (
	"errors"
	"os"
	"sync"
)

var (
	// ErrNilRoot reports a missing borrowed directory root.
	ErrNilRoot = errors.New("retained directory: nil root")
	// ErrUnsupported reports that this platform has no safe implementation.
	ErrUnsupported = errors.New("retained directory: platform unsupported")
	// ErrInvalidBasename reports a path or non-name passed to a basename operation.
	ErrInvalidBasename = errors.New("retained directory: invalid single basename")
	// ErrInvalidOpenMode reports a mode other than ReadOnly or ReadWrite.
	ErrInvalidOpenMode = errors.New("retained directory: invalid open mode")
	// ErrNotRegular reports that an opened existing entry is not a regular file.
	ErrNotRegular = errors.New("retained directory: existing entry is not regular")
)

// OpenMode selects whether OpenRegular returns a read-only or read-write file.
// Neither mode creates, truncates, appends, or follows a final symlink.
type OpenMode uint8

const (
	// ReadOnly opens an existing regular file for reading.
	ReadOnly OpenMode = iota
	// ReadWrite opens an existing regular file for reading and positioned writing.
	ReadWrite
)

// Directory owns an independent os.Root and descriptor for one directory
// identity. Do not copy it after opening. The owner serializes OpenRegular,
// CreateExclusive, Sync, and Close; both opened and created file descriptors
// transfer to their caller.
type Directory struct {
	mu       sync.Mutex
	root     *os.Root
	dir      *os.File
	closed   bool
	closeErr error
}

// validBasename permits policy-neutral single path components. Product wrappers
// impose their own filename codec before calling the retained owner.
func validBasename(name string) bool {
	if name == "" || name == "." || name == ".." {
		return false
	}
	for index := 0; index < len(name); index++ {
		if name[index] == '/' || name[index] == '\\' || name[index] == 0 {
			return false
		}
	}
	return true
}
