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
	recovered, _, err := recoverWAL(source, fileSize, limits)
	return recovered, err
}

// RecoverForAppend reads one stable captured WAL view and returns the recovered
// prefix and the exclusive physical end of its last complete, semantically
// admitted WriteBatch. The end is zero when no complete batch was admitted.
// Any error withholds both results. It does not modify or truncate source.
func RecoverForAppend(source io.ReaderAt, fileSize int64, limits Limits) (Recovered, int64, error) {
	return recoverWAL(source, fileSize, limits)
}

// recoverWAL is the common traversal for both public entry points. It does not
// expose the private memtable until replay reaches successful EOF.
func recoverWAL(source io.ReaderAt, fileSize int64, limits Limits) (Recovered, int64, error) {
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
	for {
		record, ok, err := stream.Next()
		if err != nil {
			return Recovered{}, 0, err
		}
		if !ok {
			break
		}
		span, err := storageleveldbwalbatchapply.Apply(&memtable, record.Bytes, limits.MaxOperations, limits.MaxFieldBytes)
		if err != nil {
			return Recovered{}, 0, err
		}
		if span.Present && (!hasSequence || span.Last > lastSequence) {
			lastSequence = span.Last
			hasSequence = true
		}
	}
	lastRecordEnd, _ := stream.LastRecordEnd()
	return Recovered{Run: memtable.Freeze(), LastSequence: lastSequence, HasSequence: hasSequence}, lastRecordEnd, nil
}
