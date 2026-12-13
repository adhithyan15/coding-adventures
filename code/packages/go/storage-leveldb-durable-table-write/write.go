// Package storageleveldbdurabletablewrite writes already assembled table bytes
// to one canonical LevelDB table name and acknowledges file and directory sync.
package storageleveldbdurabletablewrite

import (
	"errors"
	"io"
	"math"
	"reflect"

	storageexactwriteat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at"
	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
)

var (
	ErrNilDirectory  = errors.New("durable table write: directory is nil")
	ErrInvalidLimits = errors.New("durable table write: invalid byte limit")
	ErrEmptyBytes    = errors.New("durable table write: table bytes are empty")
	ErrTableTooLarge = errors.New("durable table write: table exceeds byte limit")
	ErrNilFile       = errors.New("durable table write: create returned a nil file")
)

// File is one newly acquired exclusive table handle. It is closed exactly once
// on every path; no handle escapes Write.
type File interface {
	io.WriterAt
	Sync() error
	Close() error
}

// Directory creates one canonical basename exclusively and syncs its entry.
// Any nonnil File returned by CreateExclusive transfers to Write, even when
// the callback also returns an error.
type Directory interface {
	CreateExclusive(name string) (File, error)
	Sync() error
}

// Limits bounds the opaque table byte slice. The caller is responsible for
// supplying structurally valid assembled SST bytes; this package does not
// inspect or admit table contents.
type Limits struct {
	MaxTableBytes uint64
}

// Stage is one durability protocol boundary.
type Stage uint8

const (
	StageNoEffects Stage = iota
	StageReserved
	StageCreateAttempted
	StageCreated
	StageWriteAttempted
	StageWritten
	StageFileSyncAttempted
	StageFileSynced
	StageCloseAttempted
	StageFileClosed
	StageDirectorySyncAttempted
	StageDirectorySynced
)

// Receipt reports the selected canonical name, next allocator cursor, last
// acknowledged durability boundary, and the latest attempted boundary.
// EntryMayExist is conservative and remains true after every create attempt.
// CleanupCloseError is secondary to the exact first returned operation error.
type Receipt struct {
	FileNumber        uint64
	FileName          string
	NextCursor        storageleveldbfilenumberreservation.Cursor
	LastAcknowledged  Stage
	LastAttempted     Stage
	FailureStage      Stage
	CreateAttempted   bool
	EntryMayExist     bool
	CleanupCloseError error
	Ready             bool
}

// Write exclusively creates the cursor's canonical `.ldb` basename, writes
// the complete byte slice at offset zero, syncs the file, closes it, then syncs
// the containing directory. The caller must serialize cursor allocation and
// adopt Receipt.NextCursor after every create attempt. A possibly visible file
// is never unlinked or reuses its number. No filesystem effects occur before
// successful input/cursor/name admission. Errors return the exact first lower
// error; any acquired file closes once and later close errors are secondary.
func Write(cursor storageleveldbfilenumberreservation.Cursor, tableBytes []byte, limits Limits, directory Directory) (Receipt, error) {
	if nilInterface(directory) {
		return Receipt{}, ErrNilDirectory
	}
	if limits.MaxTableBytes == 0 || limits.MaxTableBytes > uint64(^uint(0)>>1) || limits.MaxTableBytes > math.MaxInt64 {
		return Receipt{}, ErrInvalidLimits
	}
	if len(tableBytes) == 0 {
		return Receipt{}, ErrEmptyBytes
	}
	if uint64(len(tableBytes)) > limits.MaxTableBytes {
		return Receipt{}, ErrTableTooLarge
	}

	number, next, ticket, err := cursor.ReserveTicket()
	if err != nil {
		return Receipt{}, err
	}
	name, err := storageleveldbfilename.Format(storageleveldbfilename.File{Kind: storageleveldbfilename.Table, Number: number})
	if err != nil {
		_, _ = next.Release(ticket, storageleveldbfilenumberreservation.EffectsConfirmedAbsent)
		return Receipt{}, err
	}
	receipt := Receipt{
		FileNumber:       number,
		FileName:         name,
		NextCursor:       next,
		LastAcknowledged: StageReserved,
	}

	receipt.LastAttempted = StageCreateAttempted
	receipt.CreateAttempted = true
	receipt.EntryMayExist = true
	file, createErr := directory.CreateExclusive(name)
	if createErr != nil {
		receipt.FailureStage = StageCreateAttempted
		consumeTicket(next, ticket, storageleveldbfilenumberreservation.EffectsUncertain)
		return fail(receipt, file, createErr)
	}
	if nilInterface(file) {
		receipt.FailureStage = StageCreateAttempted
		consumeTicket(next, ticket, storageleveldbfilenumberreservation.EffectsUncertain)
		return receipt, ErrNilFile
	}
	receipt.LastAcknowledged = StageCreated
	consumeTicket(next, ticket, storageleveldbfilenumberreservation.EffectsOccurred)

	receipt.LastAttempted = StageWriteAttempted
	if err := storageexactwriteat.Write(file, tableBytes, 0); err != nil {
		receipt.FailureStage = StageWriteAttempted
		return fail(receipt, file, err)
	}
	receipt.LastAcknowledged = StageWritten

	receipt.LastAttempted = StageFileSyncAttempted
	if err := file.Sync(); err != nil {
		receipt.FailureStage = StageFileSyncAttempted
		return fail(receipt, file, err)
	}
	receipt.LastAcknowledged = StageFileSynced

	receipt.LastAttempted = StageCloseAttempted
	closeErr := file.Close()
	if closeErr != nil {
		receipt.FailureStage = StageCloseAttempted
		return receipt, closeErr
	}
	receipt.LastAcknowledged = StageFileClosed

	receipt.LastAttempted = StageDirectorySyncAttempted
	if err := directory.Sync(); err != nil {
		receipt.FailureStage = StageDirectorySyncAttempted
		return receipt, err
	}
	receipt.LastAcknowledged = StageDirectorySynced
	receipt.Ready = true
	return receipt, nil
}

func consumeTicket(cursor storageleveldbfilenumberreservation.Cursor, ticket storageleveldbfilenumberreservation.Ticket, effects storageleveldbfilenumberreservation.Effects) {
	_, _ = cursor.Release(ticket, effects)
}

func fail(receipt Receipt, file File, first error) (Receipt, error) {
	if !nilInterface(file) {
		receipt.LastAttempted = StageCloseAttempted
		receipt.CleanupCloseError = file.Close()
	}
	return receipt, first
}

func nilInterface(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	switch reflected.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return reflected.IsNil()
	default:
		return false
	}
}
