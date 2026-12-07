// Package storageleveldbwalcatalogrecovery replays a selected ordered set of
// LevelDB WAL files without exposing a partial recovery result.
package storageleveldbwalcatalogrecovery

import (
	"errors"
	"fmt"
	"io/fs"
	"reflect"

	storageleveldbdatafileopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-data-file-open"
	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
)

var (
	ErrNilDirectory = errors.New("LevelDB WAL catalog recovery: nil directory")
	ErrLogOrder     = errors.New("LevelDB WAL catalog recovery: logs are not positive and strictly increasing")
)

// Stage identifies which operation failed for one catalog log.
type Stage uint8

const (
	StageOpen Stage = iota + 1
	StageReplay
	StageClose
)

// FileError associates the first failure with the exact selected log and
// operation stage. Unwrap returns the original error.
type FileError struct {
	Log   storageleveldbwalcatalog.Log
	Stage Stage
	Err   error
}

func (failure *FileError) Error() string {
	return fmt.Sprintf("LevelDB WAL catalog recovery: log %q (%d), stage %d: %v", failure.Log.Name, failure.Log.Number, failure.Stage, failure.Err)
}

func (failure *FileError) Unwrap() error { return failure.Err }

// Run holds the detached replay result for one completely processed WAL.
type Run struct {
	Log  storageleveldbwalcatalog.Log
	File storageleveldbwalfilerecovery.Recovered
}

// Recovered is the private result of every selected WAL, published only after
// all files have replayed and closed successfully.
type Recovered struct {
	Runs         []Run
	LastSequence uint64
	HasSequence  bool
}

// Recover opens and replays each selected log in ascending order. It closes
// each held file before opening the next one. Any refusal returns the zero
// Recovered result rather than a completed prefix. The caller retains the
// directory and keeps its selected file contents stable for the call.
func Recover(directory fs.FS, logs []storageleveldbwalcatalog.Log, limits storageleveldbwalfilerecovery.Limits) (Recovered, error) {
	if absentDirectory(directory) {
		return Recovered{}, ErrNilDirectory
	}
	for index, log := range logs {
		if log.Number == 0 || (index > 0 && log.Number <= logs[index-1].Number) {
			return Recovered{}, ErrLogOrder
		}
	}
	if len(logs) == 0 {
		return Recovered{}, nil
	}

	runs := make([]Run, 0, len(logs))
	var lastSequence uint64
	var hasSequence bool
	for _, log := range logs {
		file, err := storageleveldbdatafileopen.Open(directory, log.Name, storageleveldbfilename.Log, log.Number)
		if err != nil {
			return Recovered{}, &FileError{Log: log, Stage: StageOpen, Err: err}
		}

		replayed, replayErr := storageleveldbwalfilerecovery.Recover(file, file.Size(), limits)
		closeErr := file.Close()
		if replayErr != nil {
			return Recovered{}, &FileError{Log: log, Stage: StageReplay, Err: replayErr}
		}
		if closeErr != nil {
			return Recovered{}, &FileError{Log: log, Stage: StageClose, Err: closeErr}
		}

		runs = append(runs, Run{Log: log, File: replayed})
		if replayed.HasSequence && (!hasSequence || replayed.LastSequence > lastSequence) {
			lastSequence = replayed.LastSequence
			hasSequence = true
		}
	}
	return Recovered{Runs: runs, LastSequence: lastSequence, HasSequence: hasSequence}, nil
}

func absentDirectory(directory fs.FS) bool {
	if directory == nil {
		return true
	}
	value := reflect.ValueOf(directory)
	return value.Kind() == reflect.Ptr && value.IsNil()
}
