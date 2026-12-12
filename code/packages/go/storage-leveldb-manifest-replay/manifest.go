// Package storageleveldbmanifestreplay decodes VersionEdit records from a
// bounded LevelDB 1.23 log manifest.
package storageleveldbmanifestreplay

import (
	"errors"
	"fmt"
	"io"

	storageleveldblogreplaystream "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

var ErrLogCorruption = errors.New("LevelDB manifest replay: log corruption")

// Report is one physical or logical corruption observation from log replay.
type Report = storageleveldblogreplaystream.Report

// CorruptionError retains the first report that stopped manifest replay.
type CorruptionError struct {
	Report Report
}

func (err *CorruptionError) Error() string {
	return fmt.Sprintf("LevelDB manifest replay: corruption at offset %d", err.Report.Offset)
}

func (err *CorruptionError) Unwrap() error { return ErrLogCorruption }

// Record is one decoded, detached VersionEdit at its physical starting offset.
type Record struct {
	Offset int64
	Edit   storageleveldbversionedit.Edit
}

// Reader replays one stable file view. Calls must be serialized. Copies share
// the same replay state.
type Reader struct {
	state *readerState
}

type readerState struct {
	lower            storageleveldblogreplaystream.Reader
	maxEntries       int
	maxField         uint32
	sticky           error
	exhausted        bool
	lastRecordEnd    int64
	hasLastRecordEnd bool
}

// New creates a no-read manifest replay view with bounded record and field
// admission. The caller must keep the selected file view stable while reading.
func New(reader io.ReaderAt, fileSize int64, maxRecordBytes int, maxEntries int, maxFieldBytes uint32) (Reader, error) {
	state := &readerState{maxEntries: maxEntries, maxField: maxFieldBytes}
	lower, err := storageleveldblogreplaystream.NewWithReportPolicy(reader, fileSize, maxRecordBytes, func(report storageleveldblogreplaystream.Report) error {
		return &CorruptionError{Report: report}
	})
	if err != nil {
		return Reader{}, err
	}
	if _, err := storageleveldbversionedit.Decode(nil, maxEntries, maxFieldBytes); err != nil {
		return Reader{}, err
	}
	state.lower = lower
	return Reader{state: state}, nil
}

// Next returns the next decoded VersionEdit. A corruption report, source
// error, or wire decoding error is sticky and is never followed by another
// lower replay call.
func (reader *Reader) Next() (Record, bool, error) {
	if reader == nil || reader.state == nil || reader.state.exhausted {
		return Record{}, false, nil
	}
	state := reader.state
	if state.sticky != nil {
		return Record{}, false, state.sticky
	}
	lowerRecord, ok, err := state.lower.Next()
	if err != nil {
		return Record{}, false, state.fail(err)
	}
	if !ok {
		state.exhausted = true
		return Record{}, false, nil
	}
	edit, err := storageleveldbversionedit.Decode(lowerRecord.Bytes, state.maxEntries, state.maxField)
	if err != nil {
		return Record{}, false, state.fail(err)
	}
	state.lastRecordEnd, state.hasLastRecordEnd = state.lower.LastRecordEnd()
	return Record{Offset: lowerRecord.Offset, Edit: edit}, true, nil
}

// LastRecordEnd returns the exclusive physical file offset after the most
// recent VersionEdit that Next decoded successfully. It does not read from the
// source. The value is shared by Reader copies and remains unchanged after EOF
// or any replay failure. A complete log record with an invalid VersionEdit
// does not advance the safe end. A repair caller must still require clean
// replay through EOF: this value remains useful progress after a fatal error,
// but by itself does not prove that truncating the remaining file is safe.
func (reader *Reader) LastRecordEnd() (int64, bool) {
	if reader == nil || reader.state == nil || !reader.state.hasLastRecordEnd {
		return 0, false
	}
	return reader.state.lastRecordEnd, true
}

func (state *readerState) fail(err error) error {
	state.sticky = err
	return err
}
