// Package storageleveldbwalfilerecovery replays one stable physical LevelDB
// WAL file into a private versioned memtable and exposes it only at EOF.
package storageleveldbwalfilerecovery

import (
	"errors"
	"fmt"
	"io"

	storageleveldblogreplaystream "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream"
	storageleveldbwalbatchapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-batch-apply"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var ErrLogCorruption = errors.New("LevelDB WAL recovery: log corruption")

// ErrEntryLimit reports that replay would install more WriteBatch operations
// than the caller's per-file conservative entry budget.
var ErrEntryLimit = errors.New("LevelDB WAL recovery: entry limit exceeded")

// CorruptionError retains the exact report that stopped physical replay.
type CorruptionError struct {
	Report storageleveldblogreplaystream.Report
}

func (err *CorruptionError) Error() string {
	return fmt.Sprintf("LevelDB WAL recovery: corruption at offset %d", err.Report.Offset)
}

func (err *CorruptionError) Unwrap() error { return ErrLogCorruption }

// Limits bounds the physical logical-record size, operations in one batch, and
// bytes in each WriteBatch key or value field.
type Limits struct {
	MaxRecordBytes int
	MaxOperations  int
	MaxFieldBytes  uint32
}

// Recovered is one complete detached WAL result. HasSequence distinguishes a
// real sequence zero from an empty file or batches containing no operations.
type Recovered struct {
	Run          storagelsmversionedmemtable.FrozenRun
	LastSequence uint64
	HasSequence  bool
}

// Recover applies one stable physical WAL view to a private memtable. It does
// not close or retain source, and returns no prefix if any report or record
// refuses. It shares traversal and error behavior with RecoverForAppend.
func Recover(source io.ReaderAt, fileSize int64, limits Limits) (Recovered, error) {
	recovered, _, err := recoverWAL(source, fileSize, limits, ^uint64(0))
	return recovered, err
}

// RecoverWithEntryLimit replays one stable physical WAL view with a maximum
// operation-count budget for this file. The budget is conservative: each
// decoded WriteBatch operation is charged as one possible retained memtable
// entry, even if a later operation replaces the same internal key. A zero
// budget admits empty files and batches but refuses the first nonempty batch.
// The source is borrowed and is not closed. Any refusal withholds the entire
// recovered prefix.
func RecoverWithEntryLimit(source io.ReaderAt, fileSize int64, limits Limits, maxEntries uint64) (Recovered, error) {
	recovered, _, err := recoverWAL(source, fileSize, limits, maxEntries)
	return recovered, err
}

// RecoverForAppend reads one stable captured WAL view and returns the recovered
// prefix and the exclusive physical end of its last complete, semantically
// admitted WriteBatch. The end is zero when no complete batch was admitted.
// Any error withholds both results. It does not modify or truncate source.
func RecoverForAppend(source io.ReaderAt, fileSize int64, limits Limits) (Recovered, int64, error) {
	return recoverWAL(source, fileSize, limits, ^uint64(0))
}

// RecoverForAppendWithEntryLimit is RecoverForAppend with a conservative
// per-file WriteBatch operation budget. On any refusal it returns a zero
// result and zero physical end. The borrowed source is never closed.
func RecoverForAppendWithEntryLimit(source io.ReaderAt, fileSize int64, limits Limits, maxEntries uint64) (Recovered, int64, error) {
	return recoverWAL(source, fileSize, limits, maxEntries)
}

// recoverWAL is the common traversal for both public entry points. It does not
// expose the private memtable until replay reaches successful EOF.
func recoverWAL(source io.ReaderAt, fileSize int64, limits Limits, maxEntries uint64) (Recovered, int64, error) {
	stream, err := storageleveldblogreplaystream.NewWithReportPolicy(source, fileSize, limits.MaxRecordBytes, func(report storageleveldblogreplaystream.Report) error {
		return &CorruptionError{Report: report}
	})
	if err != nil {
		return Recovered{}, 0, err
	}
	if limits.MaxOperations < 0 {
		return Recovered{}, 0, storageleveldbwritebatch.ErrInvalidOperationLimit
	}

	var memtable storagelsmversionedmemtable.Memtable
	var lastSequence uint64
	var hasSequence bool
	remainingEntries := maxEntries
	for {
		record, ok, err := stream.Next()
		if err != nil {
			return Recovered{}, 0, err
		}
		if !ok {
			break
		}
		prepared, err := storageleveldbwalbatchapply.Prepare(record.Bytes, limits.MaxOperations, limits.MaxFieldBytes)
		if err != nil {
			return Recovered{}, 0, err
		}
		span := prepared.Span()
		batchEntries := uint64(0)
		if span.Present {
			batchEntries = span.Last - span.First + 1
			if batchEntries > remainingEntries {
				return Recovered{}, 0, ErrEntryLimit
			}
		}
		if _, err := storageleveldbwalbatchapply.InstallPrepared(&memtable, prepared); err != nil {
			return Recovered{}, 0, err
		}
		remainingEntries -= batchEntries
		if span.Present && (!hasSequence || span.Last > lastSequence) {
			lastSequence = span.Last
			hasSequence = true
		}
	}
	lastRecordEnd, _ := stream.LastRecordEnd()
	return Recovered{Run: memtable.Freeze(), LastSequence: lastSequence, HasSequence: hasSequence}, lastRecordEnd, nil
}
