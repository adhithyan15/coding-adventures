package storageleveldbreadwrite

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strconv"
	"sync"
	"testing"
	"time"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbrecoveredpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-recovered-point"
	storageleveldbtablepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcoldcleanupplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-cold-cleanup-plan"
	storageleveldbwalretirementexecute "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-execute"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
)

func newWALCleanupDB(t *testing.T) (DB, *os.Root, string) {
	t.Helper()
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		_ = root.Close()
		t.Fatalf("CreateLockedRoot: %v", err)
	}
	t.Cleanup(func() {
		_ = db.Close()
		_ = root.Close()
	})
	return db, root, path
}

func addObsoleteWAL(t *testing.T, path, name string) {
	t.Helper()
	if err := os.WriteFile(filepath.Join(path, name), []byte("stale"), 0o600); err != nil {
		t.Fatal(err)
	}
}

func TestCleanupObsoleteWALsUsesFreshManifestAndProtectsLiveWALs(t *testing.T) {
	db, _, path := newWALCleanupDB(t)
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	active := db.state.wal.ActiveLog.Name
	pending := db.state.pending.ActiveLog.Name
	addObsoleteWAL(t, path, "000001.log")
	addObsoleteWAL(t, path, "0.log") // PrevLogNumber is zero, so LevelDB keeps it.

	receipt, err := db.CleanupObsoleteWALs()
	if err != nil || receipt.Stage != storageleveldbwalretirementexecute.StageDurable || len(receipt.Attempts) != 1 || receipt.Attempts[0].Log.Name != "000001.log" {
		t.Fatalf("CleanupObsoleteWALs=(%+v,%v)", receipt, err)
	}
	if _, err := os.Stat(filepath.Join(path, "000001.log")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("obsolete WAL remains: %v", err)
	}
	for _, live := range []string{active, pending, "0.log"} {
		if _, err := os.Stat(filepath.Join(path, live)); err != nil {
			t.Fatalf("retained WAL %s: %v", live, err)
		}
	}
}

type coldCleanupFaultDirectory struct {
	rotationDirectory
	mu               sync.Mutex
	removed          []string
	syncCalls        int
	removeName       string
	removeErr        error
	removeAfterError bool
	removeOnlyOnce   bool
	blockedName      string
	entered          chan struct{}
	release          chan struct{}
	enteredOnce      sync.Once
	syncErr          error
}

func (directory *coldCleanupFaultDirectory) RemoveObservedWAL(name string) error {
	directory.mu.Lock()
	directory.removed = append(directory.removed, name)
	callNumber := len(directory.removed)
	directory.mu.Unlock()
	if name == directory.blockedName && directory.entered != nil {
		directory.enteredOnce.Do(func() { close(directory.entered) })
		<-directory.release
	}
	if name == directory.removeName && directory.removeErr != nil && (!directory.removeOnlyOnce || callNumber == 1) {
		if directory.removeAfterError {
			if err := directory.coldEffects().RemoveObservedWAL(name); err != nil {
				return err
			}
		}
		return directory.removeErr
	}
	return directory.coldEffects().RemoveObservedWAL(name)
}

func (directory *coldCleanupFaultDirectory) Sync() error {
	directory.mu.Lock()
	directory.syncCalls++
	directory.mu.Unlock()
	if err := directory.rotationDirectory.(interface{ Sync() error }).Sync(); err != nil {
		return err
	}
	return directory.syncErr
}

func (directory *coldCleanupFaultDirectory) coldEffects() interface{ RemoveObservedWAL(string) error } {
	return directory.rotationDirectory.(interface{ RemoveObservedWAL(string) error })
}

func (directory *coldCleanupFaultDirectory) snapshotCalls() ([]string, int) {
	directory.mu.Lock()
	defer directory.mu.Unlock()
	return append([]string(nil), directory.removed...), directory.syncCalls
}

func TestCleanupObsoleteWALsRetriesExactNamesAfterLostUnlinkAcknowledgement(t *testing.T) {
	db, _, path := newWALCleanupDB(t)
	addObsoleteWAL(t, path, "000001.log")
	sentinel := errors.New("unlink happened but acknowledgement was lost")
	fault := &coldCleanupFaultDirectory{
		rotationDirectory: db.state.rotationDir,
		removeName:        "000001.log",
		removeErr:         sentinel,
		removeAfterError:  true,
		removeOnlyOnce:    true,
	}
	db.state.rotationDir = fault

	first, err := db.CleanupObsoleteWALs()
	if err != sentinel || first.Stage != storageleveldbwalretirementexecute.StageRemovalsIncomplete {
		t.Fatalf("first cleanup=(%+v,%v)", first, err)
	}
	if _, err := os.Stat(filepath.Join(path, "000001.log")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("lost unlink did not take effect: %v", err)
	}
	// This newly observed alias is deliberately outside the first pass's exact
	// authorization and must not be added by its retry.
	addObsoleteWAL(t, path, "1.log")
	second, err := db.CleanupObsoleteWALs()
	if err != nil || second.Stage != storageleveldbwalretirementexecute.StageDurable || len(second.Attempts) != 1 || second.Attempts[0].Log.Name != "000001.log" || second.Attempts[0].Disposition != storageleveldbwalretirementexecute.DispositionAbsent {
		t.Fatalf("retry=(%+v,%v)", second, err)
	}
	if _, err := os.Stat(filepath.Join(path, "1.log")); err != nil {
		t.Fatalf("retry expanded authorization to new alias: %v", err)
	}
	removed, syncs := fault.snapshotCalls()
	if !reflect.DeepEqual(removed, []string{"000001.log", "000001.log"}) || syncs != 1 {
		t.Fatalf("callbacks removed=%q syncs=%d", removed, syncs)
	}
}

func TestCleanupObsoleteWALsRetriesLostDirectorySyncAfterAllNamesAbsent(t *testing.T) {
	db, _, path := newWALCleanupDB(t)
	addObsoleteWAL(t, path, "000001.log")
	sentinel := errors.New("directory sync acknowledgement lost")
	fault := &coldCleanupFaultDirectory{rotationDirectory: db.state.rotationDir, syncErr: sentinel}
	db.state.rotationDir = fault
	first, err := db.CleanupObsoleteWALs()
	if err != sentinel || first.Stage != storageleveldbwalretirementexecute.StageDirectorySyncUncertain {
		t.Fatalf("first cleanup=(%+v,%v)", first, err)
	}
	if _, err := os.Stat(filepath.Join(path, "000001.log")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("WAL survived first remove: %v", err)
	}
	fault.syncErr = nil
	second, err := db.CleanupObsoleteWALs()
	if err != nil || second.Stage != storageleveldbwalretirementexecute.StageDurable || len(second.Attempts) != 1 || second.Attempts[0].Disposition != storageleveldbwalretirementexecute.DispositionAbsent {
		t.Fatalf("retry=(%+v,%v)", second, err)
	}
	removed, syncs := fault.snapshotCalls()
	if !reflect.DeepEqual(removed, []string{"000001.log", "000001.log"}) || syncs != 2 {
		t.Fatalf("callbacks removed=%q syncs=%d", removed, syncs)
	}
}

func TestCleanupRetryRefusesAbsentTargetSelectedByFreshCounters(t *testing.T) {
	logs := []storageleveldbwalcatalog.Log{{Number: 0, Name: "0.log"}}
	if err := validateColdCleanupTargets(logs, 2, 0, storageleveldbwalcatalog.Log{Number: 2}, storageleveldbwalcatalog.Log{}, false); err != ErrWALCleanupTargetLive {
		t.Fatalf("absent newly selected target validation=%v", err)
	}
}

func FuzzCleanupTargetAdmissionMatchesFreshCounters(f *testing.F) {
	f.Add(uint64(2), uint64(0), uint64(1), uint64(4), uint64(5), false, false)
	f.Add(uint64(2), uint64(0), uint64(0), uint64(4), uint64(5), false, true)
	f.Add(uint64(7), uint64(3), uint64(3), uint64(8), uint64(9), true, true)
	f.Add(^uint64(0), uint64(5), uint64(4), uint64(4), uint64(4), true, true)
	f.Fuzz(func(t *testing.T, logNumber, prevLogNumber, number, activeNumber, pendingNumber uint64, hasPending, present bool) {
		name := strconv.FormatUint(number, 10) + ".log"
		var observed []string
		if present {
			observed = []string{name}
		}
		fresh, err := storageleveldbwalcoldcleanupplan.Compose(storageleveldbwalcoldcleanupplan.Input{
			ObservedNames: observed,
			LogNumber:     logNumber,
			PrevLogNumber: prevLogNumber,
		})
		if err != nil {
			t.Fatalf("single observed name refused: %v", err)
		}
		obsolete := number < logNumber && number != prevLogNumber
		if present && (len(fresh.Obsolete) == 1) != obsolete {
			t.Fatalf("fresh classification=%+v number=%d counters=(%d,%d)", fresh, number, logNumber, prevLogNumber)
		}
		if !present && (len(fresh.Obsolete) != 0 || len(fresh.Keep) != 0) {
			t.Fatalf("absent listing produced plan: %+v", fresh)
		}
		active := storageleveldbwalcatalog.Log{Number: activeNumber}
		pending := storageleveldbwalcatalog.Log{Number: pendingNumber}
		admissionErr := validateColdCleanupTargets([]storageleveldbwalcatalog.Log{{Number: number, Name: name}}, logNumber, prevLogNumber, active, pending, hasPending)
		wantAdmitted := obsolete && number != activeNumber && (!hasPending || number != pendingNumber)
		if (admissionErr == nil) != wantAdmitted {
			t.Fatalf("admission err=%v wantAdmitted=%t target=%d counters=(%d,%d) active=%d pending=%d hasPending=%t present=%t", admissionErr, wantAdmitted, number, logNumber, prevLogNumber, activeNumber, pendingNumber, hasPending, present)
		}
	})
}

func TestCleanupObsoleteWALsRefusesUnlockedBusyPoisonedAndChangedViews(t *testing.T) {
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	unlocked, _, err := OpenRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	addObsoleteWAL(t, path, "000001.log")
	if receipt, err := unlocked.CleanupObsoleteWALs(); err != ErrWALCleanupUnavailable || receipt.Stage != storageleveldbwalretirementexecute.StageNoEffects {
		t.Fatalf("unlocked cleanup=(%+v,%v)", receipt, err)
	}
	if _, err := os.Stat(filepath.Join(path, "000001.log")); err != nil {
		t.Fatalf("unlocked cleanup changed name: %v", err)
	}
	if err := unlocked.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}

	locked, _, path := newWALCleanupDB(t)
	addObsoleteWAL(t, path, "000001.log")
	fault := &coldCleanupFaultDirectory{rotationDirectory: locked.state.rotationDir}
	locked.state.rotationDir = fault
	locked.state.flushPoison = errors.New("uncertain manifest")
	if _, err := locked.CleanupObsoleteWALs(); !errors.Is(err, ErrFlushPoisoned) {
		t.Fatalf("poisoned cleanup=%v", err)
	}
	locked.state.flushPoison = nil
	locked.state.flushDone = make(chan struct{})
	if _, err := locked.CleanupObsoleteWALs(); err != ErrFlushInProgress {
		t.Fatalf("busy cleanup=%v", err)
	}
	locked.state.flushDone = nil
	if removed, syncs := fault.snapshotCalls(); len(removed) != 0 || syncs != 0 {
		t.Fatalf("refusal callbacks=%q syncs=%d", removed, syncs)
	}
	locked.state.flushDone = nil
	originalCurrent, err := os.ReadFile(filepath.Join(path, "CURRENT"))
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(path, "CURRENT"), []byte("not a current pointer\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := locked.CleanupObsoleteWALs(); err == nil {
		t.Fatal("invalid CURRENT unexpectedly admitted cleanup")
	}
	if removed, syncs := fault.snapshotCalls(); len(removed) != 0 || syncs != 0 {
		t.Fatalf("discovery refusal callbacks=%q syncs=%d", removed, syncs)
	}
	if err := os.WriteFile(filepath.Join(path, "CURRENT"), originalCurrent, 0o600); err != nil {
		t.Fatal(err)
	}
	locked.state.older.Manifest.Snapshot.Counters.LastSequence++
	if _, err := locked.CleanupObsoleteWALs(); err != ErrWALCleanupViewChanged {
		t.Fatalf("stale cleanup=%v", err)
	}
	if removed, syncs := fault.snapshotCalls(); len(removed) != 0 || syncs != 0 {
		t.Fatalf("stale-view callbacks=%q syncs=%d", removed, syncs)
	}
	locked.state.older.Manifest.Snapshot.Counters.LastSequence--
	active := locked.state.wal.ActiveLog
	locked.state.wal.ActiveLog = storageleveldbwalcatalog.Log{Number: 1, Name: "000001.log"}
	if _, err := locked.CleanupObsoleteWALs(); err != ErrWALCleanupTargetLive {
		t.Fatalf("active-target cleanup=%v", err)
	}
	if removed, syncs := fault.snapshotCalls(); len(removed) != 0 || syncs != 0 {
		t.Fatalf("active-target callbacks=%q syncs=%d", removed, syncs)
	}
	locked.state.wal.ActiveLog = active
}

func TestCleanupObsoleteWALsKeepsReadsWritesAndCloseLeaseDuringCallbacks(t *testing.T) {
	db, root, path := newWALCleanupDB(t)
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("before"), Value: []byte("visible")}}); err != nil {
		t.Fatal(err)
	}
	addObsoleteWAL(t, path, "000001.log")
	entered, release := make(chan struct{}), make(chan struct{})
	fault := &coldCleanupFaultDirectory{
		rotationDirectory: db.state.rotationDir,
		blockedName:       "000001.log",
		entered:           entered,
		release:           release,
	}
	db.state.rotationDir = fault
	type outcome struct {
		receipt storageleveldbwalretirementexecute.Receipt
		err     error
	}
	completed := make(chan outcome, 1)
	go func() { receipt, err := db.CleanupObsoleteWALs(); completed <- outcome{receipt, err} }()
	select {
	case <-entered:
	case <-time.After(5 * time.Second):
		t.Fatal("cleanup did not enter unlink callback")
	}
	point, err := db.Get([]byte("before"))
	if err != nil || point.Point.Kind != storageleveldbtablepoint.Value || string(point.Point.Value) != "visible" || point.Source != storageleveldbrecoveredpoint.SourceWAL {
		t.Fatalf("Get during cleanup=%+v err=%v", point, err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("during"), Value: []byte("active")}}); err != nil {
		t.Fatalf("Write during cleanup: %v", err)
	}
	rotated, err := db.RotateWAL()
	if err != nil || !rotated.Installed {
		t.Fatalf("RotateWAL during cleanup=(%+v,%v)", rotated, err)
	}
	newActive, newPending := db.state.wal.ActiveLog.Name, db.state.pending.ActiveLog.Name
	if newActive == "000001.log" || newPending == "000001.log" {
		t.Fatalf("rotation selected cleanup target: active=%s pending=%s", newActive, newPending)
	}
	secondRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	lease, lockErr := storageleveldbdirectorylock.Acquire(secondRoot)
	if lockErr == nil {
		_ = lease.Close()
		t.Fatal("LOCK was released during cleanup")
	}
	if !errors.Is(lockErr, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("contending lock error=%v", lockErr)
	}
	if err := secondRoot.Close(); err != nil {
		t.Fatal(err)
	}
	closeDone := make(chan error, 1)
	go func() { closeDone <- db.Close() }()
	select {
	case err := <-closeDone:
		t.Fatalf("Close returned before cleanup completed: %v", err)
	case <-time.After(30 * time.Millisecond):
	}
	close(release)
	select {
	case got := <-completed:
		if got.err != nil || got.receipt.Stage != storageleveldbwalretirementexecute.StageDurable {
			t.Fatalf("cleanup=(%+v,%v)", got.receipt, got.err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("cleanup did not finish after callback release")
	}
	select {
	case err := <-closeDone:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("Close did not resume after cleanup")
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}
