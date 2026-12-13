// Package storagelsmrunstoreretaindirectory adapts a retained directory to the
// injectable backend expected by storage-lsm-run-store.
package storagelsmrunstoreretaindirectory

import (
	"errors"
	"fmt"
	"io"
	"io/fs"

	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	storagelsmrunstore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-store"
)

var (
	// ErrNilDirectory reports a missing borrowed retained-directory owner.
	ErrNilDirectory = errors.New("LSM run directory backend: nil retained directory")
	// ErrZeroNamespace reports an invalid zero namespace token.
	ErrZeroNamespace = errors.New("LSM run directory backend: namespace token is zero")
	// ErrInvalidRunID reports a zero Store-issued ID.
	ErrInvalidRunID = errors.New("LSM run directory backend: run ID must be positive")
	// ErrInvalidExtent reports a negative size from the opened file descriptor.
	ErrInvalidExtent = errors.New("LSM run directory backend: negative file extent")
)

// Backend maps one caller-issued namespace token and store-issued ID to a
// generated basename. The token must be unique for this retained directory
// while files from any earlier Store using that token may remain. The
// Directory is borrowed and must stay open through store close and cleanup.
type Backend struct {
	directory *storageleveldbretaineddirectory.Directory
	namespace uint64
}

// New borrows one retained directory and a caller-issued nonzero namespace
// token. It performs no filesystem operations. Use a distinct token for each
// independent Store namespace in that directory.
func New(directory *storageleveldbretaineddirectory.Directory, namespace uint64) (*Backend, error) {
	if directory == nil {
		return nil, ErrNilDirectory
	}
	if namespace == 0 {
		return nil, ErrZeroNamespace
	}
	return &Backend{directory: directory, namespace: namespace}, nil
}

// CreateExclusive creates the exact generated basename with mode 0600. An
// EEXIST and lower preflight refusals (closed owner, unsupported platform, or
// invalid basename) prove no creation and are classified NoEffect. Other lower
// failures are Unknown because they do not establish namespace ownership. Any
// returned handle transfers to the RunStore even when an error accompanies it;
// this adapter does not close such a handle itself.
func (backend *Backend) CreateExclusive(id storagelsmrunstore.ID) (io.WriteCloser, storagelsmrunstore.CreateOutcome, error) {
	name, err := backend.admit(id)
	if err != nil {
		return nil, storagelsmrunstore.CreateNoEffect, err
	}
	file, err := backend.directory.CreateExclusive(name, 0o600)
	if err == nil {
		if file == nil {
			return nil, storagelsmrunstore.CreateCreated, storagelsmrunstore.ErrNilFile
		}
		return file, storagelsmrunstore.CreateCreated, nil
	}
	if file != nil {
		return file, storagelsmrunstore.CreateUnknown, err
	}
	if knownNoEffect(err) {
		return nil, storagelsmrunstore.CreateNoEffect, err
	}
	return nil, storagelsmrunstore.CreateUnknown, err
}

func knownNoEffect(err error) bool {
	return errors.Is(err, fs.ErrExist) ||
		errors.Is(err, fs.ErrClosed) ||
		errors.Is(err, storageleveldbretaineddirectory.ErrUnsupported) ||
		errors.Is(err, storageleveldbretaineddirectory.ErrInvalidBasename)
}

// Open opens one generated existing regular file read-only and reports the
// stable size observed from that descriptor. A handle accompanies a Stat
// refusal so the RunStore can close it while preserving the raw error.
func (backend *Backend) Open(id storagelsmrunstore.ID) (storagelsmrunstore.ReadAtCloser, int64, error) {
	name, err := backend.admit(id)
	if err != nil {
		return nil, 0, err
	}
	file, err := backend.directory.OpenRegular(name, storageleveldbretaineddirectory.ReadOnly)
	if err != nil {
		if file == nil {
			return nil, 0, err
		}
		return file, 0, err
	}
	if file == nil {
		return nil, 0, storagelsmrunstore.ErrNilFile
	}
	info, err := file.Stat()
	if err != nil {
		return file, 0, err
	}
	size := info.Size()
	if size < 0 {
		return file, size, ErrInvalidExtent
	}
	return file, size, nil
}

// Remove unlinks only the generated exact basename through the retained
// directory. It never syncs implicitly and returns the lower error unchanged.
func (backend *Backend) Remove(id storagelsmrunstore.ID) error {
	name, err := backend.admit(id)
	if err != nil {
		return err
	}
	return backend.directory.UnlinkRegular(name)
}

func (backend *Backend) admit(id storagelsmrunstore.ID) (string, error) {
	if backend == nil {
		return "", ErrNilDirectory
	}
	if backend.directory == nil {
		return "", ErrNilDirectory
	}
	if id == 0 {
		return "", ErrInvalidRunID
	}
	if backend.namespace == 0 {
		return "", ErrZeroNamespace
	}
	return formatName(backend.namespace, uint64(id)), nil
}

func formatName(namespace, id uint64) string {
	return fmt.Sprintf(".lsmrun-%016x-%016x.tmp", namespace, id)
}

var _ storagelsmrunstore.Backend = (*Backend)(nil)
