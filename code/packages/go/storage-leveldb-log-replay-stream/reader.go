// Package storageleveldblogreplaystream replays checked LevelDB physical
// fragments into bounded logical records.
package storageleveldblogreplaystream

import (
	"errors"
	"io"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldblogblockcursor "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogreadblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block"
	storageleveldblogreplayphysicalfault "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-physical-fault"
	storageleveldblogreplayrecords "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records"
)

// ErrNegativeInitialOffset reports a requested replay offset below zero.
var ErrNegativeInitialOffset = errors.New("LevelDB log replay stream: negative initial offset")

// ReportKind distinguishes physical corruption reports from logical drops.
type ReportKind uint8

const (
	PhysicalBadLength ReportKind = iota
	PhysicalChecksum
	LogicalDrop
)

// Report is one physical or logical corruption observation.
type Report struct {
	Kind   ReportKind
	Offset int64
	Bytes  uint64
	Reason storageleveldblogreplayrecords.DropReason
}

// Record is one detached complete logical record at its original file offset.
type Record struct {
	Offset int64
	Bytes  []byte
}

// Reader replays one stable ReaderAt. Calls must be serialized, the value must
// remain in place after first use, and the report callback must not reenter it.
type Reader struct {
	source        io.ReaderAt
	fileSize      int64
	initialOffset int64
	offset        int64
	lastRecordEnd int64
	blockStart    int64
	observedBytes int
	cursor        storageleveldblogblockcursor.Cursor
	cursorActive  bool
	replayer      storageleveldblogreplayrecords.Replayer
	report        func(Report) error
	sticky        error
	resyncing     bool
}

// New validates the reader, declared file size, and logical record cap without
// reading. The caller must keep the selected file view stable during replay.
func New(reader io.ReaderAt, fileSize int64, maxRecordBytes int, report func(Report)) (Reader, error) {
	return NewAt(reader, fileSize, 0, maxRecordBytes, report)
}

// NewWithReportPolicy creates a zero-offset reader whose report callback may
// reject a report. A rejection stops replay before another callback, read, or
// record delivery, and becomes the reader's sticky error.
func NewWithReportPolicy(reader io.ReaderAt, fileSize int64, maxRecordBytes int, report func(Report) error) (Reader, error) {
	return newAt(reader, fileSize, 0, maxRecordBytes, report)
}

func legacyReportPolicy(report func(Report)) func(Report) error {
	if report == nil {
		return nil
	}
	return func(observation Report) error {
		report(observation)
		return nil
	}
}

// NewAt starts physical replay from the block containing initialOffset. A
// request in the final five bytes of a block starts at the next block because
// no physical header can begin there. A positive offset activates LevelDB-
// style record-boundary resynchronization. The initial offset and any rounded
// block start at or beyond fileSize cause no source read.
func NewAt(reader io.ReaderAt, fileSize, initialOffset int64, maxRecordBytes int, report func(Report)) (Reader, error) {
	return newAt(reader, fileSize, initialOffset, maxRecordBytes, legacyReportPolicy(report))
}

func newAt(reader io.ReaderAt, fileSize, initialOffset int64, maxRecordBytes int, report func(Report) error) (Reader, error) {
	if reader == nil {
		return Reader{}, storageexactreadat.ErrNilReader
	}
	if fileSize < 0 {
		return Reader{}, storageleveldblogreadblock.ErrNegativeFileSize
	}
	if initialOffset < 0 {
		return Reader{}, ErrNegativeInitialOffset
	}
	replayer, err := storageleveldblogreplayrecords.New(maxRecordBytes)
	if err != nil {
		return Reader{}, err
	}
	blockBytes := int64(storageleveldblogfragment.BlockBytes)
	blockStart := initialOffset - initialOffset%blockBytes
	if initialOffset >= fileSize {
		blockStart = fileSize
	} else if initialOffset%blockBytes > blockBytes-6 {
		if fileSize-blockStart <= blockBytes {
			blockStart = fileSize
		} else {
			blockStart += blockBytes
		}
	}
	return Reader{
		source:        reader,
		fileSize:      fileSize,
		initialOffset: initialOffset,
		offset:        blockStart,
		blockStart:    blockStart,
		replayer:      replayer,
		report:        report,
		resyncing:     initialOffset > 0,
	}, nil
}

// Offset returns the next physical position, the attempted block after a
// source refusal, or the declared file end after normal exhaustion.
func (reader *Reader) Offset() int64 {
	if reader == nil {
		return 0
	}
	return reader.offset
}

// LastRecordEnd returns the exclusive physical byte offset after the most
// recent complete record successfully returned by Next. It does not return
// fileSize at EOF; false means no record has been delivered.
func (reader *Reader) LastRecordEnd() (int64, bool) {
	if reader == nil || reader.lastRecordEnd == 0 {
		return 0, false
	}
	return reader.lastRecordEnd, true
}

// Next returns one complete logical record. It does not read another block
// after completing a record in the current one.
func (reader *Reader) Next() (Record, bool, error) {
	if reader == nil || reader.source == nil {
		return Record{}, false, nil
	}
	if reader.sticky != nil {
		return Record{}, false, reader.sticky
	}
	if reader.offset == reader.fileSize {
		reader.finish()
		return Record{}, false, nil
	}

	for {
		if !reader.cursorActive {
			if err := reader.openBlock(); err != nil {
				return Record{}, false, reader.fail(err)
			}
		}

		item, ok, err := reader.cursor.Next()
		if err != nil {
			if result, reportErr := reader.handlePhysicalFault(err); reportErr != nil {
				return Record{}, false, reader.fail(reportErr)
			} else if result {
				if reader.offset == reader.fileSize {
					return Record{}, false, nil
				}
				continue
			}
			return Record{}, false, nil
		}
		if !ok {
			reader.advanceBlock()
			if reader.offset == reader.fileSize {
				return Record{}, false, nil
			}
			continue
		}

		reader.offset = reader.cursor.Offset()
		if item.Offset < reader.initialOffset {
			reader.resyncing = false
			continue
		}
		if reader.resyncing {
			switch item.Fragment.Type {
			case storageleveldblogfragment.Middle:
				continue
			case storageleveldblogfragment.Last:
				reader.resyncing = false
				continue
			default:
				reader.resyncing = false
			}
		}
		outcome, err := reader.replayer.Feed(item.Offset, item.Fragment)
		if err != nil {
			reader.offset = item.Offset
			return Record{}, false, reader.fail(err)
		}
		if err := reader.emitLogical(item.Offset, reader.cursor.Offset(), outcome.Drop); err != nil {
			return Record{}, false, reader.fail(err)
		}
		if outcome.Complete {
			reader.lastRecordEnd = reader.cursor.Offset()
			return Record{Offset: outcome.Offset, Bytes: outcome.Bytes}, true, nil
		}
	}
}

func (reader *Reader) openBlock() error {
	reader.offset = reader.blockStart
	cursor, err := storageleveldblogreadblock.OpenForReplay(reader.source, reader.fileSize, reader.blockStart)
	if err != nil {
		return err
	}
	remaining := reader.fileSize - reader.blockStart
	readLength := remaining
	if readLength > int64(storageleveldblogfragment.BlockBytes) {
		readLength = int64(storageleveldblogfragment.BlockBytes)
	}
	reader.observedBytes = int(readLength)
	reader.cursor = cursor
	reader.cursorActive = true
	return nil
}

func (reader *Reader) handlePhysicalFault(fault error) (bool, error) {
	reader.resyncing = false
	faultOffset := reader.cursor.Offset()
	reader.offset = faultOffset
	blockEnd := reader.blockStart + int64(reader.observedBytes)
	decision, err := storageleveldblogreplayphysicalfault.Classify(reader.blockStart, reader.observedBytes, faultOffset, fault)
	if err != nil {
		return false, err
	}
	switch decision.Action {
	case storageleveldblogreplayphysicalfault.EndOfFile:
		reader.finish()
		return false, nil
	case storageleveldblogreplayphysicalfault.SkipBlock:
	case storageleveldblogreplayphysicalfault.ReportBadLength:
		if err := reader.emitAt(Report{Kind: PhysicalBadLength, Offset: faultOffset, Bytes: uint64(decision.DropBytes)}, blockEnd); err != nil {
			return false, err
		}
	case storageleveldblogreplayphysicalfault.ReportChecksum:
		if err := reader.emitAt(Report{Kind: PhysicalChecksum, Offset: faultOffset, Bytes: uint64(decision.DropBytes)}, blockEnd); err != nil {
			return false, err
		}
	default:
		return false, storageleveldblogreplayphysicalfault.ErrUnexpectedFault
	}
	drop := reader.replayer.BadPhysical()
	if err := reader.emitLogical(faultOffset, blockEnd, drop); err != nil {
		return false, err
	}
	reader.advanceBlock()
	return true, nil
}

func (reader *Reader) advanceBlock() {
	reader.cursorActive = false
	reader.cursor = storageleveldblogblockcursor.Cursor{}
	if reader.fileSize-reader.blockStart <= int64(storageleveldblogfragment.BlockBytes) {
		reader.finish()
		return
	}
	reader.blockStart += int64(storageleveldblogfragment.BlockBytes)
	reader.offset = reader.blockStart
}

func (reader *Reader) finish() {
	reader.replayer.End()
	reader.cursorActive = false
	reader.cursor = storageleveldblogblockcursor.Cursor{}
	reader.offset = reader.fileSize
}

func (reader *Reader) emitLogical(offset, consumed int64, drop storageleveldblogreplayrecords.Drop) error {
	if drop.Reason == storageleveldblogreplayrecords.NoDrop {
		return nil
	}
	return reader.emitAt(Report{Kind: LogicalDrop, Offset: offset, Bytes: drop.Bytes, Reason: drop.Reason}, consumed)
}

func (reader *Reader) emitAt(report Report, consumed int64) error {
	if consumed < reader.initialOffset || report.Bytes > uint64(consumed-reader.initialOffset) {
		return nil
	}
	if reader.report != nil {
		if err := reader.report(report); err != nil {
			reader.offset = report.Offset
			return err
		}
	}
	return nil
}

func (reader *Reader) fail(err error) error {
	reader.sticky = err
	reader.cursorActive = false
	reader.cursor = storageleveldblogblockcursor.Cursor{}
	return err
}
