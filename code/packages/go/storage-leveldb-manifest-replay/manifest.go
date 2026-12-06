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
	lower      storageleveldblogreplaystream.Reader
	maxEntries int
	maxField   uint32
	report     Report
	reportSeen bool
	sticky     error
	exhausted  bool
}

// New creates a no-read manifest replay view with bounded record and field
// admission. The caller must keep the selected file view stable while reading.
func New(reader io.ReaderAt, fileSize int64, maxRecordBytes int, maxEntries int, maxFieldBytes uint32) (Reader, error) {
	state := &readerState{maxEntries: maxEntries, maxField: maxFieldBytes}
	lower, err := storageleveldblogreplaystream.New(reader, fileSize, maxRecordBytes, func(report storageleveldblogreplaystream.Report) {
		if !state.reportSeen {
			state.report = report
			state.reportSeen = true
		}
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
	state.reportSeen = false
	state.report = Report{}
	lowerRecord, ok, err := state.lower.Next()
	if state.reportSeen {
		return Record{}, false, state.fail(&CorruptionError{Report: state.report})
	}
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
	return Record{Offset: lowerRecord.Offset, Edit: edit}, true, nil
}

func (state *readerState) fail(err error) error {
	state.sticky = err
	return err
}
