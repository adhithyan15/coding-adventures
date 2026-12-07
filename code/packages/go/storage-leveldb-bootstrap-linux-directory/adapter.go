// Package storageleveldbbootstraplinuxdirectory adapts a held directory
// identity to the generic LevelDB bootstrap publisher.
package storageleveldbbootstraplinuxdirectory

import (
	"errors"
	"os"
	"sync"
)

var (
	// ErrNilRoot reports a missing caller-owned root.
	ErrNilRoot = errors.New("LevelDB bootstrap Linux directory: nil root")
	// ErrUnsupported reports that this platform has no supported adapter.
	ErrUnsupported = errors.New("LevelDB bootstrap Linux directory: platform unsupported")
	// ErrInvalidName reports an operation outside the four reserved basenames.
	ErrInvalidName = errors.New("LevelDB bootstrap Linux directory: invalid basename")
	// ErrNotRegular reports a known basename whose final entry is not a regular file.
	ErrNotRegular = errors.New("LevelDB bootstrap Linux directory: entry is not regular")
	// ErrEntryChanged reports replacement of a basename during descriptor acquisition.
	ErrEntryChanged = errors.New("LevelDB bootstrap Linux directory: entry identity changed")
)

// Adapter owns the independent directory root and held directory descriptor.
// Do not copy an Adapter after first use; its mutex and owned handles must stay
// behind one stable pointer.
type Adapter struct {
	mu       sync.Mutex
	root     *os.Root
	dir      *os.File
	closed   bool
	closeErr error
}
