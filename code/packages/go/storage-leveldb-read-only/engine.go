// Package storageleveldbreadonly exposes a read-only owner over one recovered
// LevelDB directory view.
package storageleveldbreadonly

import (
	"io/fs"
	"sync"

	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldblivetableset "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-set"
	storageleveldbrecoveredpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-recovered-point"
)

const bytewiseComparator = "leveldb.BytewiseComparator"

type dbState struct {
	mu        sync.RWMutex
	closed    bool
	recovered storageleveldbdirectoryrecovery.Recovered
	tables    storageleveldblivetableset.Set
}

// DB owns one recovered read-only view. Copies share the same admitted reads
// and close lifecycle.
type DB struct {
	state *dbState
}

// Open recovers one stable directory with the exact LevelDB bytewise
// comparator, then opens and verifies the recovered live table catalog. The
// directory is borrowed. If either stage refuses, no DB is returned.
func Open(directory storageleveldbdirectoryrecovery.Directory, limits storageleveldbdirectoryrecovery.Limits) (DB, error) {
	recovered, err := storageleveldbdirectoryrecovery.Recover(directory, bytewiseComparator, limits)
	if err != nil {
		return DB{}, err
	}
	tables, err := storageleveldblivetableset.Open(directory, recovered.Tables)
	if err != nil {
		return DB{}, err
	}
	return DB{state: &dbState{
		recovered: recovered, tables: tables,
	}}, nil
}

// LastSequence is the stable maximum sequence recovered from the manifest and
// selected WAL files. It is zero on a zero DB and remains readable after Close.
func (db DB) LastSequence() uint64 {
	if db.state == nil {
		return 0
	}
	return db.state.recovered.LastSequence
}

// Get resolves a point at the explicit snapshot. The user key is borrowed for
// this call. Returned values are detached. A zero or closed DB returns
// fs.ErrClosed before snapshot validation or lower-layer access.
func (db DB) Get(user []byte, snapshot uint64) (storageleveldbrecoveredpoint.Result, error) {
	if db.state == nil {
		return storageleveldbrecoveredpoint.Result{}, fs.ErrClosed
	}
	state := db.state
	state.mu.RLock()
	defer state.mu.RUnlock()
	if state.closed {
		return storageleveldbrecoveredpoint.Result{}, fs.ErrClosed
	}
	return storageleveldbrecoveredpoint.Lookup(state.recovered, state.tables.Lookup, user, snapshot)
}

// Close excludes new Gets, waits for admitted operations through their full
// WAL and table lookup, then closes all held tables. Copies share the first
// table-set Close result. Closing a zero DB succeeds.
func (db DB) Close() error {
	if db.state == nil {
		return nil
	}
	state := db.state
	state.mu.Lock()
	state.closed = true
	state.mu.Unlock()
	return state.tables.Close()
}
