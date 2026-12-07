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
	if absent(directory) {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrNilDirectory
	}
	if open == nil {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrNilOpenFunc
	}
	if len(logs) == 0 {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrNoLogs
	}
	for index, log := range logs {
		if log.Number == 0 || (index > 0 && log.Number <= logs[index-1].Number) {
			return Recovered{}, storageleveldbwaltailrestore.Receipt{}, ErrLogOrder
		}
	}

	prefix := logs[:len(logs)-1]
	earlier, err := storageleveldbwalcatalogrecovery.Recover(directory, prefix, limits)
	if err != nil {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, err
	}
	activeLog := logs[len(logs)-1]
	active, err := storageleveldbwritablewalopen.Open(activeLog.Name, activeLog.Number, open)
	if err != nil {
		return Recovered{}, storageleveldbwaltailrestore.Receipt{}, err
	}
	highWater := manifestSequence
	if earlier.HasSequence && earlier.LastSequence > highWater {
		highWater = earlier.LastSequence
	}
	writer, receipt, err := storageleveldbheldwalwriter.Open(active, active.Size(), highWater, limits)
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
