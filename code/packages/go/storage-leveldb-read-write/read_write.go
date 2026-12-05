// Package storageleveldbreadwrite owns one existing LevelDB directory view for
// latest point reads and durable writes through its reusable newest WAL.
package storageleveldbreadwrite

import (
	"errors"
	"io/fs"
	"os"
	"sync"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldblivetableset "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-set"
	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldbrecoveredpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-recovered-point"
	storageleveldbwalpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-point"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
	storageleveldbwritablewalopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-writable-wal-open"
	storageleveldbwritablewalrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-writable-wal-recovery"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
)

// ErrNilDirectory reports a nil directory or root supplied to Open/OpenRoot.
var ErrNilDirectory = errors.New("LevelDB read-write: nil directory")

type state struct {
	mu             sync.RWMutex
	closed         bool
	closeOnce      sync.Once
	closeErr       error
	directoryLease storageleveldbdirectorylock.Lease
	tables         storageleveldblivetableset.Set
	wal            storageleveldbwritablewalrecovery.Recovered
	older          storageleveldbdirectoryrecovery.Recovered
	cutoff         uint64
}

// DB is one opened existing directory owner. Copies share lifecycle and close
// ownership. Get and Write are admitted under the lifecycle read lock.
type DB struct{ state *state }

// Open discovers and holds live tables before repairing the newest reusable
// WAL. It publishes no DB until every admission succeeds. The caller must
// provide exclusive ownership of the directory and selected files for the
// lifetime of the returned DB.
func Open(directory storageleveldbdirectoryrecovery.Directory, open storageleveldbwritablewalopen.OpenFileFunc, limits storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {
	if directory == nil {
		return DB{}, storageleveldbwaltailrestore.Receipt{}, ErrNilDirectory
	}
	discovery, err := storageleveldbdirectoryrecovery.Discover(directory, "leveldb.BytewiseComparator", limits.Manifest)
	if err != nil {
		return DB{}, storageleveldbwaltailrestore.Receipt{}, err
	}
	tables, err := storageleveldblivetableset.Open(directory, discovery.Tables)
	if err != nil {
		return DB{}, storageleveldbwaltailrestore.Receipt{}, err
	}
	wal, receipt, err := storageleveldbwritablewalrecovery.Recover(directory, discovery.Logs, discovery.Manifest.Snapshot.Counters.LastSequence, limits.WAL, open)
	if err != nil {
		_ = tables.Close()
		return DB{}, receipt, err
	}
	cutoff, err := wal.Writer.LastSequence()
	if err != nil {
		_ = wal.Close()
		_ = tables.Close()
		return DB{}, receipt, err
	}
	older := storageleveldbdirectoryrecovery.Recovered{
		Manifest: discovery.Manifest,
		Tables:   discovery.Tables,
		WAL:      wal.Earlier,
	}
	owner := &state{
		tables: tables,
		wal:    wal,
		cutoff: cutoff,
		older:  older,
	}
	return DB{state: owner}, receipt, nil
}

// OpenRoot binds discovery and the writable opener to one caller-owned root.
// The caller must provide exclusive ownership of the directory and selected
// files for the lifetime of the returned DB.
func OpenRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {
	if root == nil {
		return DB{}, storageleveldbwaltailrestore.Receipt{}, ErrNilDirectory
	}
	directory := rootDirectory{root: root}
	return Open(directory, func(name string) (fs.File, error) { return root.OpenFile(name, os.O_RDWR, 0) }, limits)
}

// OpenLockedRoot opts into a kernel-backed directory LOCK lease before
// discovery or data-file access. The lease is retained by DB until Close. Linux is
// supported; other platforms return the lock package's ErrUnsupported.
func OpenLockedRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		return DB{}, storageleveldbwaltailrestore.Receipt{}, err
	}
	db, receipt, err := OpenRoot(root, limits)
	if err != nil {
		_ = lease.Close()
		return DB{}, receipt, err
	}
	db.state.directoryLease = lease
	return db, receipt, nil
}

// Get returns the newest visible value or tombstone for user.
func (db DB) Get(user []byte) (storageleveldbrecoveredpoint.Result, error) {
	if db.state == nil {
		return storageleveldbrecoveredpoint.Result{}, fs.ErrClosed
	}
	db.state.mu.RLock()
	defer db.state.mu.RUnlock()
	if db.state.closed {
		return storageleveldbrecoveredpoint.Result{}, fs.ErrClosed
	}
	point, err := db.state.wal.Writer.Get(user)
	if err != nil {
		return storageleveldbrecoveredpoint.Result{}, err
	}
	active := storageleveldbwalpoint.Result{Point: point}
	if point.Kind != 0 {
		active.LogNumber = db.state.wal.ActiveLog.Number
	}
	return storageleveldbrecoveredpoint.LookupWithActive(db.state.older, db.state.tables.Lookup, user, db.state.cutoff, active)
}

// Write durably appends operations and publishes them after Sync succeeds.
func (db DB) Write(operations []storageleveldbwritebatch.Operation) (storageleveldblogdurableappend.Receipt, error) {
	if db.state == nil {
		return storageleveldblogdurableappend.Receipt{}, fs.ErrClosed
	}
	db.state.mu.RLock()
	defer db.state.mu.RUnlock()
	if db.state.closed {
		return storageleveldblogdurableappend.Receipt{}, fs.ErrClosed
	}
	return db.state.wal.Writer.Write(operations)
}

// LastSequence returns the last acknowledged sequence in this DB view.
func (db DB) LastSequence() (uint64, error) {
	if db.state == nil {
		return 0, fs.ErrClosed
	}
	db.state.mu.RLock()
	defer db.state.mu.RUnlock()
	if db.state.closed {
		return 0, fs.ErrClosed
	}
	return db.state.wal.Writer.LastSequence()
}

// Close prevents new operations and releases the owned WAL and table files.
func (db DB) Close() error {
	if db.state == nil {
		return nil
	}
	state := db.state
	state.closeOnce.Do(func() {
		state.mu.Lock()
		state.closed = true
		state.mu.Unlock()
		state.closeErr = state.wal.Close()
		if err := state.tables.Close(); state.closeErr == nil {
			state.closeErr = err
		}
		if err := state.directoryLease.Close(); state.closeErr == nil {
			state.closeErr = err
		}
	})
	return state.closeErr
}

type rootDirectory struct{ root *os.Root }

func (d rootDirectory) Open(name string) (fs.File, error) { return d.root.Open(name) }
func (d rootDirectory) ReadDir(name string) ([]fs.DirEntry, error) {
	return fs.ReadDir(d.root.FS(), name)
}
