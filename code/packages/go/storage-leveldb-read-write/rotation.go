package storageleveldbreadwrite

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"reflect"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
	storageleveldbheldwalwriter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-wal-writer"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
	storageleveldbwalrotationplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-rotation-plan"
)

var (
	// ErrRotationUnavailable reports a DB opened without a retained locked Linux directory.
	ErrRotationUnavailable = errors.New("LevelDB WAL rotation is unavailable for this DB owner")
	// ErrPreparedWALType reports an adapter returned a file without the interfaces required for a held WAL writer.
	ErrPreparedWALType = errors.New("prepared WAL adapter returned an unsupported file type")
	// ErrPreparedWALNotEmpty reports a newly created WAL that is not empty.
	ErrPreparedWALNotEmpty = errors.New("prepared WAL is not empty")
)

// RotationReceipt distinguishes durable WAL preparation from live writer
// installation. CleanupCloseError records a file-close refusal separately from
// the first operation error returned by RotateWAL.
type RotationReceipt struct {
	Preparation       storageleveldbwalprepare.Receipt
	Installed         bool
	CleanupCloseError error
}

type rotationDirectory interface {
	storageleveldbwalprepare.Directory
	RemoveWAL(string) error
	Close() error
}

type preparedWriterDevice interface {
	io.ReaderAt
	io.WriterAt
	io.Closer
	Stat() (fs.FileInfo, error)
	Truncate(int64) error
	Sync() error
}

type liveWAL struct {
	ActiveLog storageleveldbwalcatalog.Log
	Writer    *storageleveldbheldwalwriter.Writer
	closer    io.Closer
}

func (wal *liveWAL) Close() error {
	if wal == nil || wal.closer == nil {
		return nil
	}
	return wal.closer.Close()
}

func recoveredFileCursor(manifestNext uint64, names []string) (storageleveldbfilenumberreservation.Cursor, error) {
	numbers := make([]uint64, 0, len(names))
	for _, name := range names {
		file, err := storageleveldbfilename.Parse(name)
		if err != nil {
			continue
		}
		switch file.Kind {
		case storageleveldbfilename.Log, storageleveldbfilename.Table, storageleveldbfilename.Descriptor, storageleveldbfilename.Temp:
			numbers = append(numbers, file.Number)
		}
	}
	return storageleveldbfilenumberreservation.Recover(manifestNext, numbers)
}

// RotateWAL makes the current WAL immutable and installs a durably prepared
// successor as the active writer. It is available only for DBs returned by a
// locked-root constructor that retained the same directory identity. The DB
// serializes rotation against reads, writes, and Close. A prepared file is
// installed only after exclusive creation, file and directory sync, regular
// empty-file admission, and a successful held-writer restore. On any refusal
// before installation the old writer remains active and the preparation
// receipt reports any attempted effects and consumed file number.
func (db DB) RotateWAL() (RotationReceipt, error) {
	if db.state == nil {
		return RotationReceipt{}, fs.ErrClosed
	}
	state := db.state
	state.mu.Lock()
	defer state.mu.Unlock()
	if state.closed {
		return RotationReceipt{}, fs.ErrClosed
	}
	if state.rotationDir == nil {
		if state.rotationErr != nil {
			return RotationReceipt{}, state.rotationErr
		}
		return RotationReceipt{}, ErrRotationUnavailable
	}
	if state.pending != nil {
		return RotationReceipt{}, storageleveldbwalrotationplan.ErrImmutablePending
	}
	if _, err := state.wal.Writer.Write(nil); err != nil {
		return RotationReceipt{}, err
	}
	lastSequence, err := state.wal.Writer.LastSequence()
	if err != nil {
		return RotationReceipt{}, err
	}
	if state.fileCursorErr != nil {
		return RotationReceipt{}, state.fileCursorErr
	}
	rotationState := storageleveldbwalrotationplan.State{
		ActiveWAL:    state.wal.ActiveLog.Number,
		LastSequence: lastSequence,
	}
	prepared, prepareErr := storageleveldbwalprepare.Prepare(rotationState, state.fileCursor, state.rotationDir)
	receipt := RotationReceipt{Preparation: prepared.Receipt}
	if prepared.Receipt.CreateAttempted {
		state.fileCursor = prepared.Receipt.NextCursor
	}
	if prepareErr != nil {
		return receipt, prepareErr
	}
	if !prepared.Receipt.Ready || prepared.File == nil {
		return receipt, storageleveldbwalprepare.ErrNilFile
	}

	device, ok := prepared.File.(preparedWriterDevice)
	if !ok {
		receipt.CleanupCloseError = prepared.File.Close()
		return receipt, ErrPreparedWALType
	}
	info, err := device.Stat()
	if err != nil {
		receipt.CleanupCloseError = device.Close()
		return receipt, err
	}
	if absentValue(info) || !info.Mode().IsRegular() {
		receipt.CleanupCloseError = device.Close()
		return receipt, ErrPreparedWALType
	}
	if info.Size() != 0 {
		receipt.CleanupCloseError = device.Close()
		return receipt, fmt.Errorf("size %d: %w", info.Size(), ErrPreparedWALNotEmpty)
	}
	writer, _, err := storageleveldbheldwalwriter.Open(device, info.Size(), lastSequence, state.walLimits)
	if err != nil {
		receipt.CleanupCloseError = device.Close()
		return receipt, err
	}

	previous := state.wal
	state.pending = &previous
	state.wal = liveWAL{
		ActiveLog: storageleveldbwalcatalog.Log{Number: prepared.Receipt.Candidate.ActiveWAL, Name: prepared.Receipt.WALName},
		Writer:    writer,
		closer:    device,
	}
	receipt.Installed = true
	return receipt, nil
}

func absentValue(value any) bool {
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
