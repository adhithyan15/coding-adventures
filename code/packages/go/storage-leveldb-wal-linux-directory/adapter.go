// Package storageleveldbwallinuxdirectory adapts one held Linux directory
// identity to the generic WAL preparation callback.
package storageleveldbwallinuxdirectory

import (
	"errors"
	"os"
	"sync"

	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
)

var (
	// ErrNilRoot reports a missing borrowed root.
	ErrNilRoot = errors.New("LevelDB WAL Linux directory: nil root")
	// ErrUnsupported reports that no adapter is provided on this platform.
	ErrUnsupported = errors.New("LevelDB WAL Linux directory: platform unsupported")
	// ErrInvalidName reports a name that is not a canonical numbered WAL basename.
	ErrInvalidName = errors.New("LevelDB WAL Linux directory: invalid WAL basename")
)

// Adapter owns an independent root and retained directory handle. Do not copy
// an Adapter after first use. The caller must hold the database's exclusive
// lease and serialize preparation against Close.
type Adapter struct {
	mu       sync.Mutex
	root     *os.Root
	dir      *os.File
	closed   bool
	closeErr error
}

var _ storageleveldbwalprepare.Directory = (*Adapter)(nil)
