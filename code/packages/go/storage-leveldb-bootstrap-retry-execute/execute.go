// Package storageleveldbbootstrapretryexecute applies a checked bootstrap
// retry plan through caller-supplied filesystem callbacks.
//
// It contains no operating-system adapter. Directory callbacks define the
// concrete identity, no-follow and no-replace guarantees described below.
package storageleveldbbootstrapretryexecute

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"reflect"
	"sort"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageexactwriteat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at"
	storageleveldbbootstrapassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess"
	storageleveldbbootstrapretryplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-retry-plan"
)

var (
	ErrNilDirectory      = errors.New("LevelDB bootstrap retry executor: directory is nil")
	ErrNilFile           = errors.New("LevelDB bootstrap retry executor: callback returned a nil file")
	ErrNotRegular        = errors.New("LevelDB bootstrap retry executor: verified entry is not regular")
	ErrSizeChanged       = errors.New("LevelDB bootstrap retry executor: verified entry size changed")
	ErrBytesChanged      = errors.New("LevelDB bootstrap retry executor: verified entry bytes changed")
	ErrHandlesRetained   = errors.New("LevelDB bootstrap retry executor: plan reached readiness with retained file handles")
	ErrActionsAfterReady = errors.New("LevelDB bootstrap retry executor: planner placed actions after readiness boundary")
)

// File is a retained file handle used for exact verification and writes.
// Directory.OpenExisting must open the named final component without following
// symlinks and return a handle to the same qualified entry. Directory methods
// must keep callbacks scoped to the held directory identity.
type File interface {
	io.ReaderAt
	io.WriterAt
	Stat() (fs.FileInfo, error)
	Sync() error
	Close() error
}

// Directory provides the effects needed to execute one canonical plan.
// OpenExisting must not follow a final symlink; CreateExclusive must fail if
// the name exists; PublishNoReplace must atomically move source to destination
// only when destination is absent. Callbacks may return both a nonnil File and
// an error; Apply owns and closes that handle while preserving the callback's
// error as the first failure.
type Directory interface {
	OpenExisting(name string) (File, error)
	CreateExclusive(name string, mode fs.FileMode) (File, error)
	Sync() error
	PublishNoReplace(source, destination string) error
}

// Receipt describes completed and uncertain effects. LastAttempt and Failure
// are detached descriptions of the last action attempted and its first error.
// CurrentMayBeVisible is conservative: it is true for an initially published
// CURRENT and before a no-replace publication attempt, even if that callback
// returns an error. CurrentPublished means the callback confirmed publication.
// ReadyForOpen means all preceding plan actions completed; this package does
// not open a database or transfer a lease.
type Receipt struct {
	Projection          storageleveldbbootstrapassess.Projection
	CompletedActions    int
	LastAttempt         storageleveldbbootstrapretryplan.Action
	Failure             storageleveldbbootstrapretryplan.Action
	CurrentMayBeVisible bool
	CurrentPublished    bool
	ReadyForOpen        bool
	CleanupCloseError   error
}

// Apply composes and executes the only plan admitted for snapshot and limits.
// The caller must keep snapshot stable through this call and provide one
// directory whose callbacks remain bound to the same held namespace. Handles
// returned by callbacks become owned by Apply and are closed exactly once.
// On any operation failure, all still-held files are closed in sorted-name
// order; the operation error remains the returned first error and the first
// cleanup close error is retained separately in Receipt.
func Apply(snapshot storageleveldbbootstrapassess.Snapshot, maxManifestRecordBytes int, maxFieldBytes uint32, directory Directory) (Receipt, error) {
	var receipt Receipt
	if isNil(directory) {
		return receipt, ErrNilDirectory
	}
	plan, err := storageleveldbbootstrapretryplan.Compose(snapshot, maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		return receipt, err
	}
	receipt.Projection = plan.Projection
	if plan.Projection == storageleveldbbootstrapassess.ProjectionCurrentPublished {
		receipt.CurrentMayBeVisible = true
	}
	held := make(map[string]File)
	for index, action := range plan.Actions {
		receipt.LastAttempt = cloneAction(action)
		if action.Kind == storageleveldbbootstrapretryplan.OperationPublishNoReplace {
			receipt.CurrentMayBeVisible = true
		}
		if err, actionCleanupErr := applyAction(directory, held, action); err != nil {
			receipt.Failure = cloneAction(action)
			receipt.CleanupCloseError = firstError(actionCleanupErr, closeHeld(held))
			return receipt, err
		}
		receipt.CompletedActions++
		if action.Kind == storageleveldbbootstrapretryplan.OperationPublishNoReplace {
			receipt.CurrentPublished = true
		}
		if action.Kind == storageleveldbbootstrapretryplan.OperationValidateOpen {
			if index != len(plan.Actions)-1 {
				receipt.Failure = cloneAction(action)
				receipt.CleanupCloseError = closeHeld(held)
				return receipt, ErrActionsAfterReady
			}
			if len(held) != 0 {
				receipt.Failure = cloneAction(action)
				receipt.CleanupCloseError = closeHeld(held)
				return receipt, ErrHandlesRetained
			}
			receipt.ReadyForOpen = true
			return receipt, nil
		}
	}
	return receipt, nil
}

func applyAction(directory Directory, held map[string]File, action storageleveldbbootstrapretryplan.Action) (error, error) {
	switch action.Kind {
	case storageleveldbbootstrapretryplan.OperationVerifyExisting:
		file, err := directory.OpenExisting(action.Name)
		if err != nil {
			return err, closeReturned(file)
		}
		if isNil(file) {
			return ErrNilFile, nil
		}
		if err := verify(file, action.Expected); err != nil {
			return err, closeReturned(file)
		}
		if _, exists := held[action.Name]; exists {
			return fmt.Errorf("duplicate held file %q", action.Name), closeReturned(file)
		}
		held[action.Name] = file
		return nil, nil
	case storageleveldbbootstrapretryplan.OperationCreateExclusive:
		file, err := directory.CreateExclusive(action.Name, action.Mode)
		if err != nil {
			return err, closeReturned(file)
		}
		if isNil(file) {
			return ErrNilFile, nil
		}
		if _, exists := held[action.Name]; exists {
			return fmt.Errorf("duplicate held file %q", action.Name), closeReturned(file)
		}
		held[action.Name] = file
		return nil, nil
	case storageleveldbbootstrapretryplan.OperationWriteAt:
		file, err := getHeld(held, action.Name)
		if err != nil {
			return err, nil
		}
		return storageexactwriteat.Write(file, action.Data, action.Offset), nil
	case storageleveldbbootstrapretryplan.OperationSyncFile:
		file, err := getHeld(held, action.Name)
		if err != nil {
			return err, nil
		}
		return file.Sync(), nil
	case storageleveldbbootstrapretryplan.OperationCloseFile:
		file, err := getHeld(held, action.Name)
		if err != nil {
			return err, nil
		}
		delete(held, action.Name)
		return file.Close(), nil
	case storageleveldbbootstrapretryplan.OperationSyncDirectory:
		return directory.Sync(), nil
	case storageleveldbbootstrapretryplan.OperationPublishNoReplace:
		if _, open := held[action.Name]; open {
			return fmt.Errorf("cannot publish open staging file %q", action.Name), nil
		}
		return directory.PublishNoReplace(action.Name, action.Destination), nil
	case storageleveldbbootstrapretryplan.OperationValidateOpen:
		return nil, nil
	default:
		return fmt.Errorf("unknown retry action kind %d", action.Kind), nil
	}
}

func verify(file File, expected []byte) error {
	before, err := file.Stat()
	if err != nil {
		return err
	}
	if before == nil || !before.Mode().IsRegular() {
		return ErrNotRegular
	}
	if before.Size() != int64(len(expected)) {
		return ErrSizeChanged
	}
	actual := make([]byte, len(expected))
	if err := storageexactreadat.Read(file, actual, 0); err != nil {
		return err
	}
	if !bytes.Equal(actual, expected) {
		return ErrBytesChanged
	}
	after, err := file.Stat()
	if err != nil {
		return err
	}
	if after == nil || !after.Mode().IsRegular() {
		return ErrNotRegular
	}
	if after.Size() != int64(len(expected)) {
		return ErrSizeChanged
	}
	return nil
}

func getHeld(held map[string]File, name string) (File, error) {
	file, ok := held[name]
	if !ok {
		return nil, fmt.Errorf("no retained file handle for %q", name)
	}
	return file, nil
}

func closeReturned(file File) error {
	if !isNil(file) {
		return file.Close()
	}
	return nil
}

func closeHeld(held map[string]File) error {
	names := make([]string, 0, len(held))
	for name := range held {
		names = append(names, name)
	}
	sort.Strings(names)
	var first error
	for _, name := range names {
		file := held[name]
		delete(held, name)
		if !isNil(file) {
			if err := file.Close(); err != nil && first == nil {
				first = err
			}
		}
	}
	return first
}

func cloneAction(action storageleveldbbootstrapretryplan.Action) storageleveldbbootstrapretryplan.Action {
	action.Expected = bytes.Clone(action.Expected)
	action.Data = bytes.Clone(action.Data)
	return action
}

func isNil(value any) bool {
	if value == nil {
		return true
	}
	v := reflect.ValueOf(value)
	switch v.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return v.IsNil()
	}
	return false
}

func firstError(first, second error) error {
	if first != nil {
		return first
	}
	return second
}
