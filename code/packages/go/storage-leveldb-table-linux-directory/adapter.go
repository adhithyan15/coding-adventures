// Package storageleveldbtablelinuxdirectory adapts a retained Linux directory
// to the durable table writer's exclusive-create callback.
package storageleveldbtablelinuxdirectory

import (
	"errors"
	"sync"

	storageleveldbdurabletablewrite "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write"
	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
)

var (
	// ErrNilRoot reports a missing borrowed root.
	ErrNilRoot = errors.New("LevelDB table Linux directory: nil root")
	// ErrUnsupported reports that no adapter is provided on this platform.
	ErrUnsupported = errors.New("LevelDB table Linux directory: platform unsupported")
	// ErrInvalidName reports a basename other than a canonical numbered .ldb file.
	ErrInvalidName = errors.New("LevelDB table Linux directory: invalid table basename")
)

// Adapter owns a retained-directory owner with independent root and directory
// handles. Do not copy an Adapter after first use. The caller must hold the
// database's exclusive lease and serialize table writes against Close.
type Adapter struct {
	mu        sync.Mutex
	directory *storageleveldbretaineddirectory.Directory
	closed    bool
	closeErr  error
}

var _ storageleveldbdurabletablewrite.Directory = (*Adapter)(nil)
