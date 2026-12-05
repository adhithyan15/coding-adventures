// Package storageleveldbretaineddirectory retains one Linux directory identity
// for caller-scoped exclusive basename creation and directory sync.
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
	// ErrInvalidBasename reports a path or non-name passed to CreateExclusive.
	ErrInvalidBasename = errors.New("retained directory: invalid single basename")
)

// Directory owns an independent os.Root and descriptor for one directory
// identity. Do not copy it after opening. The owner serializes CreateExclusive,
// Sync, and Close; created file descriptors transfer to their caller.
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
