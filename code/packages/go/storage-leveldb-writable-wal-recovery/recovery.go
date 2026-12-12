// Package storageleveldbwritablewalrecovery replays a WAL prefix and holds
// the newest selected WAL for repaired, positional writes.
package storageleveldbwritablewalrecovery

import (
	"errors"
	"io/fs"
	"os"
	"reflect"

	storageleveldbheldwalwriter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-wal-writer"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
	storageleveldbwritablewalopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-writable-wal-open"
)

var (
	ErrNilDirectory = errors.New("LevelDB writable WAL recovery: nil directory")
	ErrNilOpenFunc  = errors.New("LevelDB writable WAL recovery: nil open function")
	ErrNoLogs       = errors.New("LevelDB writable WAL recovery: no reusable WAL")
	ErrLogOrder     = errors.New("LevelDB writable WAL recovery: logs are not positive and strictly increasing")
)

// Recovered contains the detached replay prefix and one held newest WAL.
// Close releases the private descriptor; Writer remains usable until Close.
type Recovered struct {
	Earlier   storageleveldbwalcatalogrecovery.Recovered
	ActiveLog storageleveldbwalcatalog.Log
	Writer    *storageleveldbheldwalwriter.Writer

	active *storageleveldbwritablewalopen.File
}

// Recover replays every selected WAL except the newest, then opens that newest
// basename exactly once through open and restores it for the held writer. The
// directory and selected names are borrowed; the newest descriptor is owned by
// the returned value until Close.
func Recover(directory fs.FS, logs []storageleveldbwalcatalog.Log, manifestSequence uint64, limits storageleveldbwalfilerecovery.Limits, open storageleveldbwritablewalopen.OpenFileFunc) (Recovered, storageleveldbwaltailrestore.Receipt, error) {
	return recover(directory, logs, manifestSequence, limits, open, nil)
}

// RecoverWithBudget preserves Recover's refusal order while applying the
// shared five catalog budgets to the entire selection, including the writable
// newest WAL. The prefix is replayed and accounted first. The newest file's
// single captured Stat size is checked before any active ReadAt, Truncate or
// Sync; exact remaining retained-entry capacity is passed to the held writer.
// Any refusal withholds the complete result and readiness receipt.
func RecoverWithBudget(directory fs.FS, logs []storageleveldbwalcatalog.Log, manifestSequence uint64, limits storageleveldbwalfilerecovery.Limits, open storageleveldbwritablewalopen.OpenFileFunc, budget storageleveldbwalcatalogrecovery.Budget) (Recovered, storageleveldbwaltailrestore.Receipt, error) {
	return recover(directory, logs, manifestSequence, limits, open, &budget)
}

func recover(directory fs.FS, logs []storageleveldbwalcatalog.Log, manifestSequence uint64, limits storageleveldbwalfilerecovery.Limits, open storageleveldbwritablewalopen.OpenFileFunc, budget *storageleveldbwalcatalogrecovery.Budget) (Recovered, storageleveldbwaltailrestore.Receipt, error) {
	if absent(directory) {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrNilDirectory
	}
	if open == nil {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrNilOpenFunc
	}
	if len(logs) == 0 {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrNoLogs
	}
	if budget != nil && uint64(len(logs)) > budget.MaxSelectedFiles {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}, storageleveldbwalcatalogrecovery.ErrSelectedFileLimit
	}
	for index, log := range logs {
		if log.Number == 0 || (index > 0 && log.Number <= logs[index-1].Number) {
			return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrLogOrder
		}
	}

	prefix := logs[:len(logs)-1]
	var earlier storageleveldbwalcatalogrecovery.Recovered
	var prefixUsage storageleveldbwalcatalogrecovery.Usage
	var err error
	if budget == nil {
		earlier, err = storageleveldbwalcatalogrecovery.Recover(directory, prefix, limits)
	} else {
		earlier, prefixUsage, err = storageleveldbwalcatalogrecovery.RecoverWithBudgetAndUsage(directory, prefix, limits, *budget)
	}
	if err != nil {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, err
	}
	activeLog := logs[len(logs)-1]
	active, err := storageleveldbwritablewalopen.Open(activeLog.Name, activeLog.Number, open)
	if err != nil {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, err
	}
	activeSize := active.Size()
	if budget != nil {
		size := uint64(activeSize)
		if size > budget.MaxFileBytes {
			_ = active.Close()
			return Recovered{}, storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}, &storageleveldbwalcatalogrecovery.FileError{Log: activeLog, Stage: storageleveldbwalcatalogrecovery.StageBudget, Err: storageleveldbwalcatalogrecovery.ErrFileByteLimit}
		}
		if size > budget.MaxTotalBytes-prefixUsage.DescriptorBytes {
			_ = active.Close()
			return Recovered{}, storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}, &storageleveldbwalcatalogrecovery.FileError{Log: activeLog, Stage: storageleveldbwalcatalogrecovery.StageBudget, Err: storageleveldbwalcatalogrecovery.ErrTotalByteLimit}
		}
	}
	highWater := manifestSequence
	if earlier.HasSequence && earlier.LastSequence > highWater {
		highWater = earlier.LastSequence
	}
	var writer *storageleveldbheldwalwriter.Writer
	var receipt storageleveldbwaltailrestore.Receipt
	if budget == nil {
		writer, receipt, err = storageleveldbheldwalwriter.Open(active, activeSize, highWater, limits)
	} else {
		remainingEntries := budget.MaxRetainedEntries - prefixUsage.RetainedEntries
		writer, receipt, err = storageleveldbheldwalwriter.OpenWithBudget(active, activeSize, highWater, limits, storageleveldbwaltailrestore.Budget{
			MaxOperationsPerFile: budget.MaxOperationsPerFile,
			MaxRetainedEntries:   remainingEntries,
		})
	}
	if err != nil {
		_ = active.Close()
		return Recovered{}, receipt, err
	}
	return Recovered{Earlier: earlier, ActiveLog: activeLog, Writer: writer, active: active}, receipt, nil
}

// RecoverRoot binds read-only replay and the writable opener to one os.Root.
func RecoverRoot(root *os.Root, logs []storageleveldbwalcatalog.Log, manifestSequence uint64, limits storageleveldbwalfilerecovery.Limits) (Recovered, storageleveldbwaltailrestore.Receipt, error) {
	if root == nil {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrNilDirectory
	}
	return Recover(root.FS(), logs, manifestSequence, limits, func(name string) (fs.File, error) {
		return root.OpenFile(name, os.O_RDWR, 0)
	})
}

// RecoverRootWithBudget binds bounded prefix replay and writable recovery to
// one caller-owned root, preserving the exact selected newest basename.
func RecoverRootWithBudget(root *os.Root, logs []storageleveldbwalcatalog.Log, manifestSequence uint64, limits storageleveldbwalfilerecovery.Limits, budget storageleveldbwalcatalogrecovery.Budget) (Recovered, storageleveldbwaltailrestore.Receipt, error) {
	if root == nil {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrNilDirectory
	}
	return RecoverWithBudget(root.FS(), logs, manifestSequence, limits, func(name string) (fs.File, error) {
		return root.OpenFile(name, os.O_RDWR, 0)
	}, budget)
}

// Close releases the newest WAL descriptor exactly once. Nil and zero values
// close cleanly. It is safe for concurrent callers.
func (recovered *Recovered) Close() error {
	if recovered == nil || recovered.active == nil {
		return nil
	}
	return recovered.active.Close()
}

func absent(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	return reflected.Kind() == reflect.Ptr && reflected.IsNil()
}
