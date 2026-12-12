// Package storageleveldblivetablepoint holds one verified live LevelDB table
// for concurrent, snapshot-aware point reads.
package storageleveldblivetablepoint

import (
	"io/fs"
	"sync"

	storageleveldbdatafileopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-data-file-open"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbliveopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-open"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
	storageleveldbpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storagesstcoverage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-coverage"
	storagesstreadtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-read-table"
)

type tableState struct {
	mu     sync.RWMutex
	closed bool
	file   *storageleveldbdatafileopen.File
	reader storagesstreadtable.Table
}

// Table owns one held manifest-bound file and its verified checked reader.
// Copies share ownership, read admission and the memoized Close result.
type Table struct {
	state *tableState
}

// Open holds the exact manifest-bound regular file, verifies its data-block
// separator coverage, then opens the reusable SST reader on that same file.
// Coverage checks read every data block once. Opening the reader then reads
// the footer and index again. The filesystem remains borrowed.
func Open(directory fs.FS, binding storageleveldbtablecatalog.Table) (Table, error) {
	file, err := storageleveldbliveopen.Open(directory, binding)
	if err != nil {
		return Table{}, err
	}

	complete := false
	defer func() {
		if !complete {
			_ = file.Close()
		}
	}()

	size := file.Size()
	if err := storagesstcoverage.Verify(file, size, storageleveldbinternalkey.Compare); err != nil {
		return Table{}, err
	}
	reader, err := storagesstreadtable.Open(file, size, storageleveldbinternalkey.Compare)
	if err != nil {
		return Table{}, err
	}
	state := &tableState{file: file, reader: reader}
	complete = true
	return Table{state: state}, nil
}

// Lookup returns the snapshot-visible value or deletion from the held table.
// Calls already admitted may run concurrently when the held file supports
// concurrent ReaderAt. Close prevents later calls and waits for in-flight
// lookups, including a successor-block read. A zero or closed Table returns
// fs.ErrClosed before checking snapshot validity or reading table data.
func (table Table) Lookup(userKey []byte, snapshot uint64) (storageleveldbpoint.Result, error) {
	if table.state == nil {
		return storageleveldbpoint.Result{}, fs.ErrClosed
	}
	state := table.state
	state.mu.RLock()
	defer state.mu.RUnlock()
	if state.closed {
		return storageleveldbpoint.Result{}, fs.ErrClosed
	}
	return storageleveldbpoint.Lookup(state.reader, userKey, snapshot)
}

// Close prevents new lookups, waits for admitted lookups, then closes the
// held file exactly once. Copies and concurrent Close calls share the first
// result. Closing a zero Table succeeds.
func (table Table) Close() error {
	if table.state == nil {
		return nil
	}
	state := table.state
	state.mu.Lock()
	state.closed = true
	file := state.file
	state.mu.Unlock()
	return file.Close()
}
