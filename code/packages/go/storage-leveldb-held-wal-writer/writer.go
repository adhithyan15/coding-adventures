// Package storageleveldbheldwalwriter owns the serialized append and mutable
// publication state for one caller-owned recovered LevelDB WAL view.
package storageleveldbheldwalwriter

import (
	"errors"
	"fmt"
	"io"
	"sync"

	storageleveldbdurablebatchcommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-batch-commit"
	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldbsequencespan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var (
	ErrNilWriter           = errors.New("LevelDB held WAL writer: writer is nil")
	ErrUninitializedWriter = errors.New("LevelDB held WAL writer: writer is not opened")
	ErrWriterPoisoned      = errors.New("LevelDB held WAL writer: append position is uncertain")
)

// Device is one stable caller-owned WAL identity that supports checked
// recovery, positioned append and durability acknowledgement. The caller
// provides exclusive file identity ownership for the lifetime of Writer.
type Device interface {
	storageleveldbwaltailrestore.Device
	io.WriterAt
}

// PoisonedWriterError is returned by later writes after the first operation
// made an ambiguous physical WAL effect. Unwrap exposes the exact original error.
type PoisonedWriterError struct {
	cause error
}

func (err *PoisonedWriterError) Error() string {
	return fmt.Sprintf("%s: %v", ErrWriterPoisoned, err.cause)
}

func (err *PoisonedWriterError) Unwrap() error { return err.cause }

func (err *PoisonedWriterError) Is(target error) bool { return target == ErrWriterPoisoned }

// Writer serializes appends while allowing reads of the old visible state
// during physical writes and Sync. It must not be copied after Open returns.
type Writer struct {
	writerMu sync.Mutex
	stateMu  sync.RWMutex

	device       Device
	limits       storageleveldbwalfilerecovery.Limits
	appendOffset int64
	lastSequence uint64
	recovered    storagelsmversionedmemtable.FrozenRun
	active       *storagelsmversionedmemtable.Memtable
	poisoned     *PoisonedWriterError
	initialized  bool
}

// FrozenRuns is a detached snapshot of both the recovered WAL prefix and the
// writer's acknowledged live memtable. LastSequence is the high-water visible
// to this owner when the snapshot was captured.
type FrozenRuns struct {
	Recovered    storagelsmversionedmemtable.FrozenRun
	Active       storagelsmversionedmemtable.FrozenRun
	LastSequence uint64
}

// Open restores one stable caller-owned device to its checked append boundary
// and creates a new active memtable. The manifest sequence is validated before
// recovery effects; the visible high-water is the maximum of the admitted
// manifest and recovered WAL sequences. The caller remains responsible for
// exclusive device identity and recapturing file size after a failed open.
func Open(device Device, fileSize int64, manifestSequence uint64, limits storageleveldbwalfilerecovery.Limits) (*Writer, storageleveldbwaltailrestore.Receipt, error) {
	return open(device, fileSize, manifestSequence, limits, nil)
}

// OpenWithBudget restores one stable caller-owned device subject to the
// bounded tail-replay operation and exact retained-entry limits. A refusal
// returns no writer and preserves the tail receipt; the device remains owned
// by the caller. Open retains its existing unbounded-by-catalog-budget API.
func OpenWithBudget(device Device, fileSize int64, manifestSequence uint64, limits storageleveldbwalfilerecovery.Limits, budget storageleveldbwaltailrestore.Budget) (*Writer, storageleveldbwaltailrestore.Receipt, error) {
	return open(device, fileSize, manifestSequence, limits, &budget)
}

func open(device Device, fileSize int64, manifestSequence uint64, limits storageleveldbwalfilerecovery.Limits, budget *storageleveldbwaltailrestore.Budget) (*Writer, storageleveldbwaltailrestore.Receipt, error) {
	if _, err := storageleveldbsequencespan.Admit(manifestSequence, 0); err != nil {
		return nil, storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}, err
	}
	var recovered storageleveldbwalfilerecovery.Recovered
	var receipt storageleveldbwaltailrestore.Receipt
	var err error
	if budget == nil {
		recovered, receipt, err = storageleveldbwaltailrestore.Restore(device, fileSize, limits)
	} else {
		recovered, receipt, err = storageleveldbwaltailrestore.RestoreWithBudget(device, fileSize, limits, *budget)
	}
	if err != nil {
		return nil, receipt, err
	}
	lastSequence := manifestSequence
	if recovered.HasSequence && recovered.LastSequence > lastSequence {
		lastSequence = recovered.LastSequence
	}
	return &Writer{
		device:       device,
		limits:       limits,
		appendOffset: receipt.AppendOffset,
		lastSequence: lastSequence,
		recovered:    recovered.Run,
		active:       storagelsmversionedmemtable.New(),
		initialized:  true,
	}, receipt, nil
}

// Get returns the latest visible value or tombstone. It captures the active
// memtable result and sequence under a read lock, then consults the immutable
// recovered run only when the active table has no visible record.
func (writer *Writer) Get(userKey []byte) (storagelsmversionedmemtable.ReadResult, error) {
	if writer == nil {
		return storagelsmversionedmemtable.ReadResult{}, ErrNilWriter
	}
	if !writer.initialized {
		return storagelsmversionedmemtable.ReadResult{}, ErrUninitializedWriter
	}
	writer.stateMu.RLock()
	sequence := writer.lastSequence
	activeResult, err := writer.active.Get(userKey, sequence)
	recovered := writer.recovered
	writer.stateMu.RUnlock()
	if err != nil {
		return storagelsmversionedmemtable.ReadResult{}, err
	}
	if activeResult.Kind != storagelsmversionedmemtable.ReadMissing {
		return activeResult, nil
	}
	return recovered.Get(userKey, sequence)
}

// LastSequence returns the latest acknowledged sequence, including the
// manifest and recovered WAL high-water captured at Open. It uses the short
// publication read lock and does not wait for a physical write or Sync.
func (writer *Writer) LastSequence() (uint64, error) {
	if writer == nil {
		return 0, ErrNilWriter
	}
	if !writer.initialized {
		return 0, ErrUninitializedWriter
	}
	writer.stateMu.RLock()
	sequence := writer.lastSequence
	writer.stateMu.RUnlock()
	return sequence, nil
}

// FreezeRuns returns immutable copies of the recovered prefix and active
// acknowledged memtable with their common sequence cutoff. It serializes with
// physical writes before taking the shared publication lock, so an in-flight
// append is either fully installed and included or not yet part of the
// snapshot. Get remains concurrent because FreezeRuns and Get share the
// read-only publication lock after writes have drained. A poisoned writer is
// refused because its physical append position may contain unacknowledged data.
func (writer *Writer) FreezeRuns() (FrozenRuns, error) {
	if writer == nil {
		return FrozenRuns{}, ErrNilWriter
	}
	writer.writerMu.Lock()
	defer writer.writerMu.Unlock()
	if !writer.initialized {
		return FrozenRuns{}, ErrUninitializedWriter
	}
	if writer.poisoned != nil {
		return FrozenRuns{}, writer.poisoned
	}
	writer.stateMu.RLock()
	defer writer.stateMu.RUnlock()
	return FrozenRuns{
		Recovered:    writer.recovered,
		Active:       writer.active.Freeze(),
		LastSequence: writer.lastSequence,
	}, nil
}

// Write appends one ordered batch at the next contiguous sequence range. A
// healthy empty batch is a zero-effect no-op: it consumes no sequence and
// performs no WAL write or Sync. Preparation refusals leave the writer
// healthy. Any error after the durable append reports a physical write attempt
// poisons this owner; the first raw error is returned unchanged, and later
// writes return a typed PoisonedWriterError retaining that cause.
func (writer *Writer) Write(operations []storageleveldbwritebatch.Operation) (storageleveldblogdurableappend.Receipt, error) {
	if writer == nil {
		return storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, ErrNilWriter
	}
	if !writer.initialized {
		return storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, ErrUninitializedWriter
	}
	writer.writerMu.Lock()
	defer writer.writerMu.Unlock()
	if writer.poisoned != nil {
		return storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, writer.poisoned
	}
	if len(operations) == 0 {
		return storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, nil
	}
	prepared, err := storageleveldbdurablebatchcommit.Prepare(writer.lastSequence+1, operations, writer.limits)
	if err != nil {
		return storageleveldblogdurableappend.Receipt{Stage: storageleveldblogdurableappend.StageNoEffects}, err
	}
	receipt, synced, err := storageleveldbdurablebatchcommit.Append(writer.device, writer.appendOffset, prepared)
	if err != nil {
		if receipt.Stage != storageleveldblogdurableappend.StageNoEffects {
			writer.poisoned = &PoisonedWriterError{cause: err}
		}
		return receipt, err
	}

	writer.stateMu.Lock()
	if err := storageleveldbdurablebatchcommit.Install(writer.active, synced); err != nil {
		writer.poisoned = &PoisonedWriterError{cause: err}
		writer.stateMu.Unlock()
		return receipt, err
	}
	span := prepared.Span()
	if span.Present {
		writer.lastSequence = span.Last
	}
	writer.appendOffset = receipt.End
	writer.stateMu.Unlock()
	return receipt, nil
}
