// Package storageleveldbwalprepare creates and syncs a candidate successor WAL
// through a caller-supplied directory. It does not swap the live writer or
// publish a table.
package storageleveldbwalprepare

import (
	"errors"
	"reflect"

	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
	storageleveldbwalrotationplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-rotation-plan"
)

var (
	// ErrNilDirectory reports a nil directory callback before allocation or IO.
	ErrNilDirectory = errors.New("WAL preparation directory is nil")
	// ErrNilFile reports a create callback that returned no usable file.
	ErrNilFile = errors.New("WAL create returned a nil file")
)

// File is the empty, exclusively created WAL handle retained for the future
// writer. On failure after acquisition, Prepare closes it exactly once.
type File interface {
	Sync() error
	Close() error
}

// Directory provides one atomic exclusive create and the namespace durability
// barrier for the resulting WAL entry. Any nonnil newly acquired handle is
// transferred to Prepare; on a create error Prepare closes it, while on success
// Prepare returns it to the caller.
type Directory interface {
	CreateExclusive(name string) (File, error)
	Sync() error
}

// Stage is the last acknowledged preparation boundary.
type Stage uint8

const (
	// StageReserved means a file number and canonical name have been selected.
	StageReserved Stage = iota + 1
	// StageCreated acknowledges an exclusive create with a usable file handle.
	StageCreated
	// StageFileSynced acknowledges the WAL file sync.
	StageFileSynced
	// StageDirectorySynced acknowledges the containing directory sync.
	StageDirectorySynced
)

// Receipt reports preparation progress. NextCursor is advanced once a name is
// selected and must be adopted even when a later operation fails; this package
// never reuses a possibly created name. CleanupCloseError is separate from the
// exact first error returned by Prepare.
type Receipt struct {
	Candidate         storageleveldbwalrotationplan.State
	WALName           string
	NextCursor        storageleveldbfilenumberreservation.Cursor
	LastAcknowledged  Stage
	CreateAttempted   bool
	EntryMayExist     bool
	CleanupCloseError error
	Ready             bool
}

// Prepared is returned on success with File held open for transfer to a later
// writer owner. On every error File is nil; Receipt may still report an
// allocation and the entry's uncertain visibility.
type Prepared struct {
	Receipt Receipt
	File    File
}

// Prepare composes its candidate internally, exclusively creates its WAL,
// syncs that file, then syncs the directory. It performs no writer swap or
// table publication. Preflight refusal returns a zero Prepared value. Once
// create is attempted, the ticket receives a terminal uncertain/occurred
// disposition and NextCursor remains advanced, including when the name already
// exists. The live owner must serialize allocation/publication, use the latest
// cursor for each call, and adopt NextCursor after every attempt; immutable
// cursor aliases do not reserve numbers globally. No rollback is attempted
// because this callback contract cannot prove both absence of effects and name
// availability.
func Prepare(state storageleveldbwalrotationplan.State, cursor storageleveldbfilenumberreservation.Cursor, directory Directory) (Prepared, error) {
	if isNilInterface(directory) {
		return Prepared{}, ErrNilDirectory
	}
	plan, err := storageleveldbwalrotationplan.PlanRotation(state, cursor)
	if err != nil {
		return Prepared{}, err
	}
	receipt := Receipt{
		Candidate:        plan.Candidate,
		WALName:          plan.NewWALName,
		NextCursor:       plan.NextCursor,
		LastAcknowledged: StageReserved,
	}

	file, createErr := directory.CreateExclusive(plan.NewWALName)
	receipt.CreateAttempted = true
	receipt.EntryMayExist = true
	if createErr != nil {
		consumeTicket(plan, storageleveldbfilenumberreservation.EffectsUncertain)
		return fail(receipt, file, createErr)
	}
	if isNilInterface(file) {
		consumeTicket(plan, storageleveldbfilenumberreservation.EffectsUncertain)
		return Prepared{Receipt: receipt}, ErrNilFile
	}
	receipt.LastAcknowledged = StageCreated
	consumeTicket(plan, storageleveldbfilenumberreservation.EffectsOccurred)

	if syncErr := file.Sync(); syncErr != nil {
		return fail(receipt, file, syncErr)
	}
	receipt.LastAcknowledged = StageFileSynced

	if syncErr := directory.Sync(); syncErr != nil {
		return fail(receipt, file, syncErr)
	}
	receipt.LastAcknowledged = StageDirectorySynced
	receipt.Ready = true
	return Prepared{Receipt: receipt, File: file}, nil
}

// Release intentionally returns ErrReleaseNotConfirmed for terminal uncertain
// or occurred effects; its atomic ticket consumption is the desired result.
func consumeTicket(plan storageleveldbwalrotationplan.Plan, effects storageleveldbfilenumberreservation.Effects) {
	_, _ = plan.NextCursor.Release(plan.Ticket, effects)
}

func fail(receipt Receipt, file File, first error) (Prepared, error) {
	if !isNilInterface(file) {
		receipt.CleanupCloseError = file.Close()
	}
	return Prepared{Receipt: receipt}, first
}

func isNilInterface(value any) bool {
	if value == nil {
		return true
	}
	rv := reflect.ValueOf(value)
	switch rv.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return rv.IsNil()
	default:
		return false
	}
}
