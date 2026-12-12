// Package storageleveldbheldmanifestwriter serializes bounded VersionEdit
// appends to one caller-owned manifest device.
package storageleveldbheldmanifestwriter

import (
	"errors"
	"fmt"
	"io"
	"reflect"
	"sync"

	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldblogrecordplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

var (
	ErrNilDevice      = errors.New("held manifest writer: device is nil")
	ErrUninitialized  = errors.New("held manifest writer: owner is not opened")
	ErrWriterPoisoned = errors.New("held manifest writer: append outcome is uncertain")
)

// SyncWriter is a borrowed positional manifest device. The owner never closes
// it; the caller must keep it stable and exclusive for the writer's lifetime.
type SyncWriter interface {
	io.WriterAt
	Sync() error
}

// Limits bound one encoded record's total bytes, decoded wire-entry count and
// individual byte-string fields.
type Limits struct {
	MaxRecordBytes int
	MaxEntries     int
	MaxFieldBytes  uint32
}

type writerState struct {
	mu     sync.Mutex
	device SyncWriter
	end    int64
	limits Limits
	poison *PoisonedError
}

// Writer serializes appends and owns only the logical end/poison state. Copies
// share that state. It borrows, and never closes, the underlying device.
type Writer struct {
	state *writerState
}

// PoisonedError retains the exact first lower error that made append progress
// uncertain. Unwrap exposes that original cause.
type PoisonedError struct {
	cause error
}

func (err *PoisonedError) Error() string {
	return fmt.Sprintf("%s: %v", ErrWriterPoisoned, err.cause)
}

func (err *PoisonedError) Unwrap() error { return err.cause }

func (err *PoisonedError) Is(target error) bool { return target == ErrWriterPoisoned }

// Receipt separates the lower physical attempt from the last logical
// end acknowledged by Sync. On a lost acknowledgement, Progress.End may be
// nonzero while AcknowledgedEnd remains at PriorEnd.
type Receipt struct {
	Progress        storageleveldblogdurableappend.Receipt
	PriorEnd        int64
	AcknowledgedEnd int64
	Poisoned        bool
}

// Open creates an append owner at a caller-admitted complete logical record
// end. It borrows device; the caller retains handle ownership and must not
// append, truncate, close, or otherwise mutate it during this owner's lifetime.
// WriterAt must perform positional writes at the supplied offsets (not append
// mode). Limits are validated without file effects.
func Open(device SyncWriter, initialEnd int64, limits Limits) (*Writer, error) {
	if absent(device) {
		return nil, ErrNilDevice
	}
	if initialEnd < 0 {
		return nil, storageleveldblogrecordplan.ErrNegativeOffset
	}
	if _, err := storageleveldbversionedit.Decode(nil, limits.MaxEntries, limits.MaxFieldBytes); err != nil {
		return nil, err
	}
	if _, err := storageleveldbversionedit.Encode(storageleveldbversionedit.Edit{}, limits.MaxRecordBytes, limits.MaxFieldBytes); err != nil {
		return nil, err
	}
	return &Writer{state: &writerState{device: device, end: initialEnd, limits: limits}}, nil
}

// Append encodes and durably appends one structured VersionEdit. Caller-owned
// slices in edit must remain stable throughout this synchronous call. Input is
// bounded by supplied entry count before Encode, then passed through the
// qualified canonical VersionEdit encoder, so callers cannot bypass admission
// with a prebuilt mutable record. Duplicate deleted-file pairs count toward
// the supplied entry budget even though the encoder canonicalizes them to one
// emitted entry. Only a successfully acknowledged Sync advances End. Any
// attempted write or uncertain Sync permanently poisons this owner and
// preserves the first cause.
func (writer *Writer) Append(edit storageleveldbversionedit.Edit) (Receipt, error) {
	if writer == nil || writer.state == nil {
		return Receipt{}, ErrUninitialized
	}
	state := writer.state
	state.mu.Lock()
	defer state.mu.Unlock()
	receipt := Receipt{PriorEnd: state.end, AcknowledgedEnd: state.end}
	if state.poison != nil {
		receipt.Progress.Stage = storageleveldblogdurableappend.StageNoEffects
		receipt.Poisoned = true
		return receipt, state.poison
	}

	if err := admitEntryBudget(edit, state.limits.MaxEntries); err != nil {
		receipt.Progress.Stage = storageleveldblogdurableappend.StageNoEffects
		return receipt, err
	}
	encoded, err := storageleveldbversionedit.Encode(edit, state.limits.MaxRecordBytes, state.limits.MaxFieldBytes)
	if err != nil {
		receipt.Progress.Stage = storageleveldblogdurableappend.StageNoEffects
		return receipt, err
	}
	progress, err := storageleveldblogdurableappend.Append(state.device, state.end, encoded)
	receipt.Progress = progress
	if err != nil {
		if progress.Stage != storageleveldblogdurableappend.StageNoEffects {
			state.poison = &PoisonedError{cause: err}
			receipt.Poisoned = true
		}
		return receipt, err
	}
	state.end = progress.End
	receipt.AcknowledgedEnd = state.end
	return receipt, nil
}

// End returns the last logical end acknowledged by a successful Sync. It does
// not move after a write attempt or lost Sync acknowledgement.
func (writer *Writer) End() int64 {
	if writer == nil || writer.state == nil {
		return 0
	}
	state := writer.state
	state.mu.Lock()
	defer state.mu.Unlock()
	return state.end
}

// Poisoned returns the retained uncertain append cause, if any. It does not
// clear poison or inspect the underlying file.
func (writer *Writer) Poisoned() error {
	if writer == nil || writer.state == nil {
		return nil
	}
	state := writer.state
	state.mu.Lock()
	defer state.mu.Unlock()
	if state.poison == nil {
		return nil
	}
	return state.poison
}

func absent(value any) bool {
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

// admitEntryBudget bounds caller-provided slices before Encode sorts and
// canonicalizes deletions. Duplicate deleted pairs count toward this supplied
// input budget even though Encode emits one canonical deletion entry.
func admitEntryBudget(edit storageleveldbversionedit.Edit, maximum int) error {
	remaining := maximum
	consume := func(count int) bool {
		if count > remaining {
			return false
		}
		remaining -= count
		return true
	}
	for _, present := range []bool{
		edit.Comparator.Present, edit.LogNumber.Present, edit.PrevLogNumber.Present,
		edit.NextFileNumber.Present, edit.LastSequence.Present,
	} {
		if present && !consume(1) {
			return storageleveldbversionedit.ErrTooManyEntries
		}
	}
	for _, count := range []int{len(edit.CompactPointers), len(edit.DeletedFiles), len(edit.NewFiles)} {
		if !consume(count) {
			return storageleveldbversionedit.ErrTooManyEntries
		}
	}
	return nil
}
