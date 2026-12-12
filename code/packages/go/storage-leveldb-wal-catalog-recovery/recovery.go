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
	ErrNilDirectory       = errors.New("LevelDB WAL catalog recovery: nil directory")
	ErrLogOrder           = errors.New("LevelDB WAL catalog recovery: logs are not positive and strictly increasing")
	ErrFileByteLimit      = errors.New("LevelDB WAL catalog recovery: file byte budget exceeded")
	ErrTotalByteLimit     = errors.New("LevelDB WAL catalog recovery: aggregate byte budget exceeded")
	ErrRetainedEntryLimit = errors.New("LevelDB WAL catalog recovery: aggregate retained-entry budget exceeded")
	ErrSelectedFileLimit  = errors.New("LevelDB WAL catalog recovery: selected-file count budget exceeded")
)

// Stage identifies which operation failed for one catalog log.
type Stage uint8

const (
	StageOpen Stage = iota + 1
	StageReplay
	StageClose
	StageBudget
)

// Budget bounds the selected-file count, bytes observed on opened WAL
// descriptors, and detached memtable entries retained across selected runs.
// Zero values are strict zero budgets. MaxOperationsPerFile is a conservative
// per-run guard charged by decoded WriteBatch operations, including repeated
// internal keys.
type Budget struct {
	MaxSelectedFiles     uint64
	MaxFileBytes         uint64
	MaxTotalBytes        uint64
	MaxOperationsPerFile uint64
	MaxRetainedEntries   uint64
}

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

// Usage reports successful bounded replay accounting. DescriptorBytes is the
// sum of sizes captured from the exact opened files, RetainedEntries is the
// sum of completed Run.Len values, and SelectedFiles is the admitted catalog
// count. It is returned only for a complete successful catalog.
type Usage struct {
	SelectedFiles   uint64
	DescriptorBytes uint64
	RetainedEntries uint64
}

// Recover opens and replays each selected log in ascending order. It closes
// each held file before opening the next one. Any refusal returns the zero
// Recovered result rather than a completed prefix. The caller retains the
// directory and keeps its selected file contents stable for the call.
func Recover(directory fs.FS, logs []storageleveldbwalcatalog.Log, limits storageleveldbwalfilerecovery.Limits) (Recovered, error) {
	recovered, _, err := recoverCatalog(directory, logs, limits, nil)
	return recovered, err
}

// RecoverWithBudget preserves Recover's admission and error order while also
// bounding selected-file count, each opened file's descriptor size, total
// selected-file bytes, per-file decoded operations, and the exact aggregate
// Run.Len() returned. After nil-directory admission, selected count is checked
// before order validation or file effects.
// The directory and selected file contents must remain stable for the call.
// Any refusal closes the current file and returns a zero Recovered result.
func RecoverWithBudget(directory fs.FS, logs []storageleveldbwalcatalog.Log, limits storageleveldbwalfilerecovery.Limits, budget Budget) (Recovered, error) {
	recovered, _, err := RecoverWithBudgetAndUsage(directory, logs, limits, budget)
	return recovered, err
}

// RecoverWithBudgetAndUsage replays and bounds a complete selected catalog,
// returning the exact successfully admitted descriptor-byte and retained-entry
// totals. Usage and Recovered are both zero on every refusal. The byte total is
// accumulated from the one held file's captured Stat size; no name is reopened
// or restatted.
func RecoverWithBudgetAndUsage(directory fs.FS, logs []storageleveldbwalcatalog.Log, limits storageleveldbwalfilerecovery.Limits, budget Budget) (Recovered, Usage, error) {
	return recoverCatalog(directory, logs, limits, &budget)
}

func recoverCatalog(directory fs.FS, logs []storageleveldbwalcatalog.Log, limits storageleveldbwalfilerecovery.Limits, budget *Budget) (Recovered, Usage, error) {
	if absentDirectory(directory) {
		return Recovered{}, Usage{}, ErrNilDirectory
	}
	if budget != nil && uint64(len(logs)) > budget.MaxSelectedFiles {
		return Recovered{}, Usage{}, ErrSelectedFileLimit
	}
	for index, log := range logs {
		if log.Number == 0 || (index > 0 && log.Number <= logs[index-1].Number) {
			return Recovered{}, Usage{}, ErrLogOrder
		}
	}
	if len(logs) == 0 {
		return Recovered{}, Usage{}, nil
	}

	runs := make([]Run, 0, len(logs))
	var lastSequence uint64
	var hasSequence bool
	var admittedBytes uint64
	var retainedEntries uint64
	for _, log := range logs {
		file, err := storageleveldbdatafileopen.Open(directory, log.Name, storageleveldbfilename.Log, log.Number)
		if err != nil {
			return Recovered{}, Usage{}, &FileError{Log: log, Stage: StageOpen, Err: err}
		}

		fileSize := file.Size()
		if budget != nil {
			size := uint64(fileSize)
			if size > budget.MaxFileBytes {
				_ = file.Close()
				return Recovered{}, Usage{}, &FileError{Log: log, Stage: StageBudget, Err: ErrFileByteLimit}
			}
			if size > budget.MaxTotalBytes-admittedBytes {
				_ = file.Close()
				return Recovered{}, Usage{}, &FileError{Log: log, Stage: StageBudget, Err: ErrTotalByteLimit}
			}
		}

		var replayed storageleveldbwalfilerecovery.Recovered
		var replayErr error
		if budget == nil {
			replayed, replayErr = storageleveldbwalfilerecovery.Recover(file, fileSize, limits)
		} else {
			replayed, replayErr = storageleveldbwalfilerecovery.RecoverWithEntryLimit(file, fileSize, limits, budget.MaxOperationsPerFile)
		}
		closeErr := file.Close()
		if replayErr != nil {
			return Recovered{}, Usage{}, &FileError{Log: log, Stage: StageReplay, Err: replayErr}
		}
		if closeErr != nil {
			return Recovered{}, Usage{}, &FileError{Log: log, Stage: StageClose, Err: closeErr}
		}
		if budget != nil {
			entries := uint64(replayed.Run.Len())
			if entries > budget.MaxRetainedEntries-retainedEntries {
				return Recovered{}, Usage{}, &FileError{Log: log, Stage: StageBudget, Err: ErrRetainedEntryLimit}
			}
			admittedBytes += uint64(fileSize)
			retainedEntries += entries
		}

		runs = append(runs, Run{Log: log, File: replayed})
		if replayed.HasSequence && (!hasSequence || replayed.LastSequence > lastSequence) {
			lastSequence = replayed.LastSequence
			hasSequence = true
		}
	}
	recovered := Recovered{Runs: runs, LastSequence: lastSequence, HasSequence: hasSequence}
	if budget == nil {
		return recovered, Usage{}, nil
	}
	return recovered, Usage{
		SelectedFiles:   uint64(len(logs)),
		DescriptorBytes: admittedBytes,
		RetainedEntries: retainedEntries,
	}, nil
}

func absentDirectory(directory fs.FS) bool {
	if directory == nil {
		return true
	}
	value := reflect.ValueOf(directory)
	return value.Kind() == reflect.Ptr && value.IsNil()
}
