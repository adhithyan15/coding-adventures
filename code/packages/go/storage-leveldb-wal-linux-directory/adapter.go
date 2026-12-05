// Package storageleveldbwallinuxdirectory adapts one held Linux directory
// identity to generic WAL preparation, directory sync and exact observed-WAL removal callbacks.
package storageleveldbwallinuxdirectory

import (
	"errors"
	"sync"

	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
)

var (
	// ErrNilRoot reports a missing borrowed root.
	ErrNilRoot = errors.New("LevelDB WAL Linux directory: nil root")
	// ErrUnsupported reports that no adapter is provided on this platform.
	ErrUnsupported = errors.New("LevelDB WAL Linux directory: platform unsupported")
	// ErrInvalidName reports a name not accepted by the requested create or
	// removal operation. Cold removal accepts parsed WAL names including zero;
	// legacy RemoveWAL and CreateExclusive remain positive-number operations.
	ErrInvalidName = errors.New("LevelDB WAL Linux directory: invalid WAL basename")
)

// Adapter owns a retained-directory owner with independent root and directory
// handles. Do not copy an Adapter after first use. The caller must hold the
// database's exclusive lease and serialize adapter operations against Close.
type Adapter struct {
	mu        sync.Mutex
	directory *storageleveldbretaineddirectory.Directory
	closed    bool
	closeErr  error
}

var _ storageleveldbwalprepare.Directory = (*Adapter)(nil)
var _ interface{ RemoveWAL(string) error } = (*Adapter)(nil)
var _ interface{ RemoveObservedWAL(string) error } = (*Adapter)(nil)
