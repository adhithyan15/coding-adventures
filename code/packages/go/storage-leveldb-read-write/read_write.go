// Package storageleveldbreadwrite owns one existing LevelDB directory view for
// latest point reads, durable writes, WAL rotation, locked WAL flush, and
// explicit obsolete-WAL cleanup.
package storageleveldbreadwrite

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"sync"

	storageboundeddirectorylisting "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bounded-directory-listing"
	storageleveldbbootstraplinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-directory"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbbootstrappublish "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish"
	storageleveldbbootstrapretryexecute "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-retry-execute"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbdurabletablewrite "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write"
	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
	storageleveldbheldmanifestwriter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-manifest-writer"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldblivetableset "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-set"
	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldbrecoveredpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-recovered-point"
	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwallinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-linux-directory"
	storageleveldbwalpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-point"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
	storageleveldbwritablewalopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-writable-wal-open"
	storageleveldbwritablewalrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-writable-wal-recovery"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
)

// ErrNilDirectory reports a nil directory or root supplied to Open/OpenRoot.
var ErrNilDirectory = errors.New("LevelDB read-write: nil directory")

// ErrDirectoryNotEmpty reports a non-bootstrap entry in a creation target.
var ErrDirectoryNotEmpty = errors.New("LevelDB read-write: creation directory is not empty")

// ExistingDirectoryEntryError identifies an entry that prevents safe initial
// database creation. Reserved bootstrap names retain the publisher's typed
// ReservedNameError instead.
type ExistingDirectoryEntryError struct{ Name string }

func (err *ExistingDirectoryEntryError) Error() string {
	return fmt.Sprintf("%s: %s", ErrDirectoryNotEmpty, err.Name)
}

func (err *ExistingDirectoryEntryError) Is(target error) bool {
	return target == ErrDirectoryNotEmpty
}

type tableDirectoryOwner interface {
	storageleveldbdurabletablewrite.Directory
	Close() error
}

type state struct {
	mu                 sync.RWMutex
	closed             bool
	closeOnce          sync.Once
	closeErr           error
	directoryLease     io.Closer
	rotationDir        rotationDirectory
	rotationErr        error
	tables             storageleveldblivetableset.Set
	wal                liveWAL
	pending            *liveWAL
	fileCursor         storageleveldbfilenumberreservation.Cursor
	fileCursorErr      error
	walLimits          storageleveldbwalfilerecovery.Limits
	older              storageleveldbdirectoryrecovery.Recovered
	cutoff             uint64
	manifestLimits     storageleveldbheldversionrecovery.Limits
	manifestFile       *os.File
	flushWriter        *storageleveldbheldmanifestwriter.Writer
	flushRoot          *os.Root
	tableReadDirectory *storageleveldbretaineddirectory.Directory
	tableDirectory     tableDirectoryOwner
	flushUnavailable   error
	flushPoison        error
	flushDone          chan struct{}
	coldWALCleanup     *coldWALCleanupPending
}

// DB is one opened existing directory owner. Copies share lifecycle and close
// ownership. Get and Write are admitted under the lifecycle read lock.
type DB struct{ state *state }

// Open discovers and holds live tables before repairing the newest reusable
// WAL. It publishes no DB until every admission succeeds. The caller must
// provide exclusive ownership of the directory and selected files for the
// lifetime of the returned DB.
func Open(directory storageleveldbdirectoryrecovery.Directory, open storageleveldbwritablewalopen.OpenFileFunc, limits storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {
	return openDirectory(directory, open, limits, nil)
}

// OpenWithWALBudget opens a DB with explicit bounds on the selected WALs and
// active writable WAL. The budget does not bound directory listing or SSTable
// admission. It preserves table-before-WAL admission and the single discovery
// snapshot used for both file-number allocation and WAL selection.
func OpenWithWALBudget(directory storageleveldbdirectoryrecovery.Directory, open storageleveldbwritablewalopen.OpenFileFunc, limits storageleveldbdirectoryrecovery.Limits, budget storageleveldbwalcatalogrecovery.Budget) (DB, storageleveldbwaltailrestore.Receipt, error) {
	return openDirectory(directory, open, limits, &budget)
}

func openDirectory(directory storageleveldbdirectoryrecovery.Directory, open storageleveldbwritablewalopen.OpenFileFunc, limits storageleveldbdirectoryrecovery.Limits, budget *storageleveldbwalcatalogrecovery.Budget) (DB, storageleveldbwaltailrestore.Receipt, error) {
	if directory == nil {
		return DB{}, storageleveldbwaltailrestore.Receipt{}, ErrNilDirectory
	}
	discovery, names, err := storageleveldbdirectoryrecovery.DiscoverWithFileNames(directory, "leveldb.BytewiseComparator", limits.Manifest)
	if err != nil {
		return DB{}, storageleveldbwaltailrestore.Receipt{}, err
	}
	return openDiscoveredDirectory(directory, open, limits, budget, discovery, names)
}

// openDiscoveredDirectory admits tables and recovers the writable WAL from
// exactly the names used to construct both catalogs and the file cursor.
func openDiscoveredDirectory(directory fs.FS, open storageleveldbwritablewalopen.OpenFileFunc, limits storageleveldbdirectoryrecovery.Limits, budget *storageleveldbwalcatalogrecovery.Budget, discovery storageleveldbdirectoryrecovery.Discovery, names []string) (DB, storageleveldbwaltailrestore.Receipt, error) {
	cursor, cursorErr := recoveredFileCursor(discovery.Manifest.Snapshot.Counters.NextFileNumber, names)
	tables, err := storageleveldblivetableset.Open(directory, discovery.Tables)
	if err != nil {
		return DB{}, storageleveldbwaltailrestore.Receipt{}, err
	}
	var wal storageleveldbwritablewalrecovery.Recovered
	var receipt storageleveldbwaltailrestore.Receipt
	if budget == nil {
		wal, receipt, err = storageleveldbwritablewalrecovery.Recover(directory, discovery.Logs, discovery.Manifest.Snapshot.Counters.LastSequence, limits.WAL, open)
	} else {
		wal, receipt, err = storageleveldbwritablewalrecovery.RecoverWithBudget(directory, discovery.Logs, discovery.Manifest.Snapshot.Counters.LastSequence, limits.WAL, open, *budget)
	}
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
		tables:         tables,
		wal:            liveWAL{ActiveLog: wal.ActiveLog, Writer: wal.Writer, closer: &wal},
		fileCursor:     cursor,
		fileCursorErr:  cursorErr,
		walLimits:      limits.WAL,
		cutoff:         cutoff,
		older:          older,
		manifestLimits: limits.Manifest,
	}
	return DB{state: owner}, receipt, nil
}

// OpenRoot binds discovery and the writable opener to one caller-owned root.
// The caller must provide exclusive ownership of the directory and selected
// files for the lifetime of the returned DB.
func OpenRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {
	return openRoot(root, limits, nil)
}

func openRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits, budget *storageleveldbwalcatalogrecovery.Budget) (DB, storageleveldbwaltailrestore.Receipt, error) {
	if root == nil {
		return DB{}, storageleveldbwaltailrestore.Receipt{}, ErrNilDirectory
	}
	directory := rootDirectory{root: root}
	open := func(name string) (fs.File, error) { return root.OpenFile(name, os.O_RDWR, 0) }
	return openDirectory(directory, open, limits, budget)
}

// OpenRootWithWALBudget binds bounded discovery and writable WAL recovery to
// one caller-owned root. The budget is applied only after referenced SSTables
// have been admitted, and the active WAL is opened through this same root.
func OpenRootWithWALBudget(root *os.Root, limits storageleveldbdirectoryrecovery.Limits, budget storageleveldbwalcatalogrecovery.Budget) (DB, storageleveldbwaltailrestore.Receipt, error) {
	return openRoot(root, limits, &budget)
}

// OpenLockedRoot opts into a kernel-backed directory LOCK lease before
// discovery or data-file access. root is borrowed only during this call; the
// lease is retained by DB until Close. Linux is supported; other platforms
// return the lock package's ErrUnsupported.
func OpenLockedRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, storageleveldbwaltailrestore.Receipt, error) {
	return openLockedRoot(root, limits, nil)
}

func openLockedRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits, budget *storageleveldbwalcatalogrecovery.Budget) (DB, storageleveldbwaltailrestore.Receipt, error) {
	return openLockedRootWithDiscovery(root, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		return openRoot(root, limits, budget)
	})
}

// openLockedRootWithDiscovery owns the common lease and adapter lifecycle for
// every locked existing-directory open. The callback runs only after the
// lease and legacy rotation adapter have been established.
func openLockedRootWithDiscovery(root *os.Root, open func() (DB, storageleveldbwaltailrestore.Receipt, error)) (DB, storageleveldbwaltailrestore.Receipt, error) {
	db, receipt, err := openLockedRootWithDiscoveryReceipt(root, open, productionLockedOpenLifecycle())
	return db, receipt.Recovery, err
}

func openLockedRootWithDiscoveryReceipt(root *os.Root, open func() (DB, storageleveldbwaltailrestore.Receipt, error), lifecycle lockedOpenLifecycle) (DB, LockedOpenReceipt, error) {
	lease, err := lifecycle.acquireLease(root)
	if err != nil {
		return DB{}, LockedOpenReceipt{}, err
	}
	if nilCloser(lease) {
		return DB{}, LockedOpenReceipt{}, errLockedOpenLeaseMissing
	}
	receipt := LockedOpenReceipt{DirectoryLease: LockedOpenResourceReceipt{Acquired: true}}
	rotationDir, rotationErr := lifecycle.openRotation(root)
	if rotationDir != nil {
		receipt.RotationAdapter.Acquired = true
	}
	db, recoveryReceipt, err := open()
	receipt.Recovery = recoveryReceipt
	if err != nil {
		if rotationDir != nil {
			receipt.RotationAdapter.CloseAttempted = true
			receipt.RotationAdapter.CloseError = rotationDir.Close()
		}
		receipt.DirectoryLease.CloseAttempted = true
		receipt.DirectoryLease.CloseError = lease.Close()
		return DB{}, receipt, err
	}
	db.state.directoryLease = lease
	db.state.rotationDir = rotationDir
	db.state.rotationErr = rotationErr
	receipt.DirectoryLease.Transferred = true
	receipt.RotationAdapter.Transferred = rotationDir != nil
	if ownedRoot, rootErr := root.OpenRoot("."); rootErr != nil {
		db.state.flushUnavailable = rootErr
	} else {
		db.state.flushRoot = ownedRoot
	}
	return db, receipt, nil
}

// OpenLockedRootWithRecoveryBudget opens an existing database while holding
// LOCK and bounds the one sorted directory snapshot used for discovery,
// cursor allocation, and WAL selection. LOCK itself counts toward the cap.
// The root is borrowed during this call; a successful DB owns the lease.
func OpenLockedRootWithRecoveryBudget(root *os.Root, limits storageleveldbdirectoryrecovery.Limits, maxDirectoryEntries uint64, budget storageleveldbwalcatalogrecovery.Budget) (DB, storageleveldbwaltailrestore.Receipt, error) {
	db, receipt, err := OpenLockedRootWithRecoveryBudgetReceipt(root, limits, maxDirectoryEntries, budget)
	return db, receipt.Recovery, err
}

// OpenLockedRootWithRecoveryBudgetReceipt is OpenLockedRootWithRecoveryBudget
// with additive evidence for helper-owned rotation-adapter and directory-lease
// cleanup when discovery or recovery refuses. Close errors remain separate
// from the returned primary error.
func OpenLockedRootWithRecoveryBudgetReceipt(root *os.Root, limits storageleveldbdirectoryrecovery.Limits, maxDirectoryEntries uint64, budget storageleveldbwalcatalogrecovery.Budget) (DB, LockedOpenReceipt, error) {
	return openLockedRootWithDiscoveryReceipt(root, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		directory := rootDirectory{root: root}
		discovery, names, err := storageleveldbdirectoryrecovery.DiscoverBounded(directory, "leveldb.BytewiseComparator", limits.Manifest, func() (storageboundeddirectorylisting.Stream, error) {
			return root.Open(".")
		}, maxDirectoryEntries)
		if err != nil {
			return DB{}, storageleveldbwaltailrestore.Receipt{}, err
		}
		openWAL := func(name string) (fs.File, error) { return root.OpenFile(name, os.O_RDWR, 0) }
		return openDiscoveredDirectory(directory, openWAL, limits, &budget, discovery, names)
	}, productionLockedOpenLifecycle())
}

// OpenLockedRootWithWALBudget acquires the existing kernel LOCK before
// discovery, applies an explicit selected-WAL budget, and transfers that same
// lease to a successful DB. A refusal releases temporary resources and the
// lease while preserving the original open error. Unsupported platforms fail
// through directorylock.Acquire before inspecting root.
func OpenLockedRootWithWALBudget(root *os.Root, limits storageleveldbdirectoryrecovery.Limits, budget storageleveldbwalcatalogrecovery.Budget) (DB, storageleveldbwaltailrestore.Receipt, error) {
	return openLockedRoot(root, limits, &budget)
}

// CreateReceipt reports bootstrap publication and subsequent WAL recovery.
// Recovery is zero when creation fails before OpenRoot succeeds.
type CreateReceipt struct {
	Bootstrap storageleveldbbootstrappublish.Receipt
	Recovery  storageleveldbwaltailrestore.Receipt
}

// RetryReceipt keeps the bootstrap action report and any subsequent writable
// WAL recovery receipt, including when the later open refuses.
type RetryReceipt struct {
	Bootstrap storageleveldbbootstrapretryexecute.Receipt
	Recovery  storageleveldbwaltailrestore.Receipt
}

// CreateLockedRoot atomically publishes a new minimal database while holding
// the directory's kernel LOCK, then opens it and transfers that same lease to
// the returned DB. Existing bootstrap names are refused without replacement.
// The directory may contain only LOCK; unrelated entries, including orphan
// WALs and old tables, are refused before bootstrap file creation.
// root is borrowed only during this call. Linux is supported; other platforms
// return the directory-lock package's ErrUnsupported.
func CreateLockedRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, CreateReceipt, error) {
	if root == nil {
		return DB{}, CreateReceipt{}, ErrNilDirectory
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		return DB{}, CreateReceipt{}, err
	}
	err = checkFreshCreateDirectory(root)
	if err != nil {
		_ = lease.Close()
		return DB{}, CreateReceipt{}, err
	}
	adapter, err := storageleveldbbootstraplinuxdirectory.Open(root)
	if err != nil {
		_ = lease.Close()
		return DB{}, CreateReceipt{}, err
	}
	bootstrapReceipt, publishErr := storageleveldbbootstrappublish.Publish(adapter, limits.Manifest.MaxRecordBytes, limits.Manifest.MaxFieldBytes)
	closeErr := adapter.Close()
	receipt := CreateReceipt{Bootstrap: bootstrapReceipt}
	if publishErr != nil {
		_ = lease.Close()
		return DB{}, receipt, publishErr
	}
	if closeErr != nil {
		_ = lease.Close()
		return DB{}, receipt, closeErr
	}
	rotationDir, rotationErr := storageleveldbwallinuxdirectory.Open(root)
	db, recoveryReceipt, err := OpenRoot(root, limits)
	if err != nil {
		if rotationDir != nil {
			_ = rotationDir.Close()
		}
		_ = lease.Close()
		return DB{}, receipt, err
	}
	receipt.Recovery = recoveryReceipt
	db.state.directoryLease = lease
	db.state.rotationDir = rotationDir
	db.state.rotationErr = rotationErr
	if ownedRoot, rootErr := root.OpenRoot("."); rootErr != nil {
		db.state.flushUnavailable = rootErr
	} else {
		db.state.flushRoot = ownedRoot
	}
	return db, receipt, nil
}

func checkFreshCreateDirectory(root *os.Root) error {
	entries, err := fs.ReadDir(root.FS(), ".")
	if err != nil {
		return err
	}
	for _, entry := range entries {
		switch entry.Name() {
		case "LOCK", storageleveldbbootstrapplan.CurrentName, storageleveldbbootstrapplan.ManifestName, storageleveldbbootstrapplan.WALName, storageleveldbbootstrappublish.CurrentTempName:
			continue
		default:
			return &ExistingDirectoryEntryError{Name: entry.Name()}
		}
	}
	return nil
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
	if db.state.pending != nil {
		olderPoint, err := db.state.pending.Writer.Get(user)
		if err != nil {
			return storageleveldbrecoveredpoint.Result{}, err
		}
		if olderPoint.Kind != 0 {
			active = storageleveldbwalpoint.Choose(active, storageleveldbwalpoint.Result{
				Point: olderPoint, LogNumber: db.state.pending.ActiveLog.Number,
			})
		}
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
		done := state.flushDone
		state.mu.Unlock()
		if done != nil {
			<-done
		}
		state.closeErr = state.wal.Close()
		if state.pending != nil {
			if err := state.pending.Close(); state.closeErr == nil {
				state.closeErr = err
			}
		}
		if err := state.tables.Close(); state.closeErr == nil {
			state.closeErr = err
		}
		if state.manifestFile != nil {
			if err := state.manifestFile.Close(); state.closeErr == nil {
				state.closeErr = err
			}
		}
		if state.tableDirectory != nil {
			if err := state.tableDirectory.Close(); state.closeErr == nil {
				state.closeErr = err
			}
		}
		if state.flushRoot != nil {
			if err := state.flushRoot.Close(); state.closeErr == nil {
				state.closeErr = err
			}
		}
		if state.tableReadDirectory != nil {
			if err := state.tableReadDirectory.Close(); state.closeErr == nil {
				state.closeErr = err
			}
		}
		if state.rotationDir != nil {
			if err := state.rotationDir.Close(); state.closeErr == nil {
				state.closeErr = err
			}
		}
		if state.directoryLease != nil {
			if err := state.directoryLease.Close(); state.closeErr == nil {
				state.closeErr = err
			}
		}
	})
	return state.closeErr
}

type rootDirectory struct{ root *os.Root }

func (d rootDirectory) Open(name string) (fs.File, error) { return d.root.Open(name) }
func (d rootDirectory) ReadDir(name string) ([]fs.DirEntry, error) {
	return fs.ReadDir(d.root.FS(), name)
}
