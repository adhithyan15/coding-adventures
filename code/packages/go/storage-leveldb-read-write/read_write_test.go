package storageleveldbreadwrite

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"io/fs"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"sync"
	"testing"
	"testing/fstest"
	"time"

	storageboundeddirectorylisting "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bounded-directory-listing"
	storageleveldbbootstrappublish "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldbheldwalwriter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-wal-writer"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbtablepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
	storageleveldbwalrotationplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-rotation-plan"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
	storagessttableindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index"
)

type memoryFile struct {
	mu          sync.Mutex
	data        []byte
	closed      int
	stats       int
	reads       int
	truncates   int
	syncs       int
	closeErr    error
	syncGate    chan struct{}
	syncEntered chan struct{}
	syncErr     error
}

func (f *memoryFile) Read([]byte) (int, error) { return 0, io.EOF }
func (f *memoryFile) Stat() (fs.FileInfo, error) {
	f.mu.Lock()
	f.stats++
	size := int64(len(f.data))
	f.mu.Unlock()
	return memInfo{size: size}, nil
}
func (f *memoryFile) Close() error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.closed++
	return f.closeErr
}
func (f *memoryFile) ReadAt(p []byte, off int64) (int, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.reads++
	if off >= int64(len(f.data)) {
		return 0, io.EOF
	}
	n := copy(p, f.data[off:])
	if n < len(p) {
		return n, io.EOF
	}
	return n, nil
}
func (f *memoryFile) WriteAt(p []byte, off int64) (int, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	end := int(off) + len(p)
	if end > len(f.data) {
		f.data = append(f.data, make([]byte, end-len(f.data))...)
	}
	copy(f.data[off:], p)
	return len(p), nil
}
func (f *memoryFile) Truncate(n int64) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.truncates++
	f.data = f.data[:n]
	return nil
}
func (f *memoryFile) Sync() error {
	f.mu.Lock()
	f.syncs++
	gate, entered, syncErr := f.syncGate, f.syncEntered, f.syncErr
	f.mu.Unlock()
	if gate != nil {
		close(entered)
		<-gate
	}
	return syncErr
}

func (f *memoryFile) armSync(err error) (<-chan struct{}, chan<- struct{}) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.syncEntered = make(chan struct{})
	f.syncGate = nil
	if err == nil {
		f.syncGate = make(chan struct{})
	}
	f.syncErr = err
	return f.syncEntered, f.syncGate
}

type memInfo struct{ size int64 }

func (m memInfo) Name() string       { return "000003.log" }
func (m memInfo) Size() int64        { return m.size }
func (m memInfo) Mode() fs.FileMode  { return 0600 }
func (m memInfo) ModTime() time.Time { return time.Time{} }
func (m memInfo) IsDir() bool        { return false }
func (m memInfo) Sys() any           { return nil }

type trackedDirectory struct {
	fstest.MapFS
	table      fs.File
	tableOpens int
	fileOpens  []string
	tableErr   error
}

func (d *trackedDirectory) Open(name string) (fs.File, error) {
	if name == "000004.ldb" {
		d.tableOpens++
		if d.tableErr != nil {
			return nil, d.tableErr
		}
		return d.table, nil
	}
	d.fileOpens = append(d.fileOpens, name)
	return d.MapFS.Open(name)
}

type tableInfo struct{}

func (tableInfo) Name() string       { return "000004.ldb" }
func (tableInfo) Size() int64        { return 74 }
func (tableInfo) Mode() fs.FileMode  { return 0600 }
func (tableInfo) ModTime() time.Time { return time.Time{} }
func (tableInfo) IsDir() bool        { return false }
func (tableInfo) Sys() any           { return nil }

type trackedTableFile struct {
	memoryFile
	closeEntered chan struct{}
	closeRelease chan struct{}
}

func (f *trackedTableFile) Stat() (fs.FileInfo, error) { return tableInfo{}, nil }
func (f *trackedTableFile) Close() error {
	if f.closeEntered != nil {
		close(f.closeEntered)
		<-f.closeRelease
	}
	return f.memoryFile.Close()
}

type syncAfterDurableFile struct {
	*os.File
	err   error
	armed bool
}

func (f *syncAfterDurableFile) Sync() error {
	if err := f.File.Sync(); err != nil {
		return err
	}
	if !f.armed {
		return nil
	}
	return f.err
}

func TestOpenWithWALBudgetSelectedCountAndTableOrdering(t *testing.T) {
	prefix := encodePutFrame(t, 1, "prefix", []byte("value"))
	active := encodePutFrame(t, 2, "active", []byte("value"))
	directory := budgetWALDirectory(t, prefix, active)
	activeOpens := 0
	got, receipt, err := OpenWithWALBudget(directory, func(string) (fs.File, error) {
		activeOpens++
		return &memoryFile{}, nil
	}, testLimits(), storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 1})
	if err != storageleveldbwalcatalogrecovery.ErrSelectedFileLimit || got.state != nil || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects || activeOpens != 0 {
		t.Fatalf("selected count refusal=(state=%v, receipt=%+v, err=%v, active=%d)", got.state, receipt, err, activeOpens)
	}
	for _, name := range directory.fileOpens {
		if name == "000001.log" || name == "000003.log" {
			t.Fatalf("selected count refusal opened WAL %q", name)
		}
	}

	tableFailure := errors.New("referenced table refused")
	tableDirectory := &trackedDirectory{MapFS: fixtureWithTable(t, true), tableErr: tableFailure}
	activeOpens = 0
	got, receipt, err = OpenWithWALBudget(tableDirectory, func(string) (fs.File, error) {
		activeOpens++
		return &memoryFile{}, nil
	}, testLimits(), storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 0})
	if err != tableFailure || got.state != nil || receipt != (storageleveldbwaltailrestore.Receipt{}) || activeOpens != 0 || tableDirectory.tableOpens != 1 {
		t.Fatalf("table-before-WAL precedence=(state=%v, receipt=%+v, err=%v, table=%d, active=%d)", got.state, receipt, err, tableDirectory.tableOpens, activeOpens)
	}
}

func TestOpenWithWALBudgetClosesHeldTablesOnRefusal(t *testing.T) {
	mapfs := fixtureWithTable(t, true)
	table := &trackedTableFile{memoryFile: memoryFile{data: mapfs["000004.ldb"].Data}}
	directory := &trackedDirectory{MapFS: mapfs, table: table}
	activeOpens := 0
	db, receipt, err := OpenWithWALBudget(directory, func(string) (fs.File, error) {
		activeOpens++
		return &memoryFile{}, nil
	}, testLimits(), storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 0})
	if err != storageleveldbwalcatalogrecovery.ErrSelectedFileLimit || db.state != nil || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects {
		t.Fatalf("budget refusal=(%v,%+v,%v)", db.state, receipt, err)
	}
	if directory.tableOpens != 1 || table.closed != 1 || activeOpens != 0 {
		t.Fatalf("refusal cleanup table-open=%d table-close=%d active-open=%d", directory.tableOpens, table.closed, activeOpens)
	}
}

func TestOpenWithWALBudgetPrefixRefusalPreventsActiveOpen(t *testing.T) {
	prefix := encodePutFrame(t, 1, "prefix", []byte("value"))
	activeBytes := encodePutFrame(t, 2, "active", []byte("value"))
	directory := budgetWALDirectory(t, prefix, activeBytes)
	activeOpens := 0
	got, receipt, err := OpenWithWALBudget(directory, func(string) (fs.File, error) {
		activeOpens++
		return &memoryFile{data: bytes.Clone(activeBytes)}, nil
	}, testLimits(), storageleveldbwalcatalogrecovery.Budget{
		MaxSelectedFiles: 2, MaxFileBytes: uint64(max(len(prefix), len(activeBytes))), MaxTotalBytes: uint64(len(prefix) + len(activeBytes)), MaxOperationsPerFile: 0, MaxRetainedEntries: 2,
	})
	if !errors.Is(err, storageleveldbwalfilerecovery.ErrEntryLimit) || got.state != nil || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects || activeOpens != 0 {
		t.Fatalf("prefix operation refusal=(state=%v, receipt=%+v, err=%v, active=%d)", got.state, receipt, err, activeOpens)
	}
}

func TestOpenWithWALBudgetSingleActiveExactCapsWriteAndReopen(t *testing.T) {
	directory := &trackedDirectory{MapFS: fixture(t)}
	active := &memoryFile{}
	budget := storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 1}
	db, receipt, err := OpenWithWALBudget(directory, func(name string) (fs.File, error) {
		if name != "000003.log" {
			t.Fatalf("opened active name %q", name)
		}
		return active, nil
	}, testLimits(), budget)
	if err != nil || receipt.Stage != storageleveldbwaltailrestore.StageReady {
		t.Fatalf("exact empty admission=(%+v,%v)", receipt, err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("bounded"), Value: []byte("write")}}); err != nil {
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}

	budget.MaxFileBytes = uint64(len(active.data))
	budget.MaxTotalBytes = uint64(len(active.data))
	budget.MaxOperationsPerFile = 1
	budget.MaxRetainedEntries = 1
	reopened, reopenReceipt, err := OpenWithWALBudget(&trackedDirectory{MapFS: fixture(t)}, func(string) (fs.File, error) { return active, nil }, testLimits(), budget)
	if err != nil || reopenReceipt.Stage != storageleveldbwaltailrestore.StageReady {
		t.Fatalf("exact cold replay=(%+v,%v)", reopenReceipt, err)
	}
	got, err := reopened.Get([]byte("bounded"))
	if err != nil || got.Point.Sequence != 1 || string(got.Point.Value) != "write" {
		t.Fatalf("bounded cold value=(%+v,%v)", got, err)
	}
	if err := reopened.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenWithWALBudgetPrefixAndActiveExactCaps(t *testing.T) {
	prefix := encodePutFrame(t, 1, "prefix", []byte("old"))
	activeBytes := encodePutFrame(t, 2, "active", []byte("new"))
	directory := budgetWALDirectory(t, prefix, activeBytes)
	active := &memoryFile{data: bytes.Clone(activeBytes)}
	budget := storageleveldbwalcatalogrecovery.Budget{
		MaxSelectedFiles: 2, MaxFileBytes: uint64(max(len(prefix), len(activeBytes))), MaxTotalBytes: uint64(len(prefix) + len(activeBytes)), MaxOperationsPerFile: 1, MaxRetainedEntries: 2,
	}
	db, receipt, err := OpenWithWALBudget(directory, func(name string) (fs.File, error) {
		if name != "000003.log" {
			t.Fatalf("active open name %q", name)
		}
		return active, nil
	}, testLimits(), budget)
	if err != nil || receipt.Stage != storageleveldbwaltailrestore.StageReady || len(db.state.older.WAL.Runs) != 1 {
		t.Fatalf("prefix+active exact admission=(%+v,%+v,%v)", db.state, receipt, err)
	}
	for key, want := range map[string]string{"prefix": "old", "active": "new"} {
		got, getErr := db.Get([]byte(key))
		if getErr != nil || string(got.Point.Value) != want {
			t.Fatalf("Get(%q)=(%+v,%v)", key, got, getErr)
		}
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenWithWALBudgetActiveByteRefusalPrecedesRead(t *testing.T) {
	data := encodePutFrame(t, 1, "active", []byte("value"))
	directory := &trackedDirectory{MapFS: fixture(t)}
	active := &memoryFile{data: bytes.Clone(data)}
	activeOpens := 0
	db, receipt, err := OpenWithWALBudget(directory, func(string) (fs.File, error) {
		activeOpens++
		return active, nil
	}, testLimits(), storageleveldbwalcatalogrecovery.Budget{
		MaxSelectedFiles: 1, MaxFileBytes: uint64(len(data) - 1), MaxTotalBytes: uint64(len(data)), MaxOperationsPerFile: 1, MaxRetainedEntries: 1,
	})
	var fileError *storageleveldbwalcatalogrecovery.FileError
	if !errors.As(err, &fileError) || fileError.Err != storageleveldbwalcatalogrecovery.ErrFileByteLimit || db.state != nil || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects {
		t.Fatalf("active byte refusal=(%v,%+v,%v)", db.state, receipt, err)
	}
	if activeOpens != 1 || active.stats != 1 || active.closed != 1 || active.reads != 0 || active.truncates != 0 || active.syncs != 0 {
		t.Fatalf("active callbacks=%d stat=%d close=%d read=%d truncate=%d sync=%d", activeOpens, active.stats, active.closed, active.reads, active.truncates, active.syncs)
	}
}

func TestOpenWithWALBudgetPreservesRawSyncErrorAndClosesActive(t *testing.T) {
	data := encodePutFrame(t, 1, "active", []byte("value"))
	syncFailure := errors.New("budgeted active sync failed")
	closeFailure := errors.New("active close failed after sync refusal")
	active := &memoryFile{data: bytes.Clone(data), syncErr: syncFailure, closeErr: closeFailure}
	db, receipt, err := OpenWithWALBudget(&trackedDirectory{MapFS: fixture(t)}, func(string) (fs.File, error) { return active, nil }, testLimits(), storageleveldbwalcatalogrecovery.Budget{
		MaxSelectedFiles: 1, MaxFileBytes: uint64(len(data)), MaxTotalBytes: uint64(len(data)), MaxOperationsPerFile: 1, MaxRetainedEntries: 1,
	})
	if err != syncFailure || db.state != nil || receipt.Stage != storageleveldbwaltailrestore.StageSyncUncertain {
		t.Fatalf("budgeted raw sync refusal=(%v,%+v,%v)", db.state, receipt, err)
	}
	if active.stats != 1 || active.closed != 1 || active.syncs != 1 || active.truncates != 0 || active.reads == 0 {
		t.Fatalf("active callbacks stat/close/read/truncate/sync=%d/%d/%d/%d/%d", active.stats, active.closed, active.reads, active.truncates, active.syncs)
	}
}

func TestOpenWithWALBudgetActiveOperationAndEntryRefusalsDoNotMutate(t *testing.T) {
	data := encodePutFrame(t, 1, "active", []byte("value"))
	for _, tc := range []struct {
		name   string
		budget storageleveldbwalcatalogrecovery.Budget
		want   error
	}{
		{name: "operation", budget: storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 1, MaxFileBytes: uint64(len(data)), MaxTotalBytes: uint64(len(data)), MaxOperationsPerFile: 0, MaxRetainedEntries: 1}, want: storageleveldbwalfilerecovery.ErrEntryLimit},
		{name: "retained-entry", budget: storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 1, MaxFileBytes: uint64(len(data)), MaxTotalBytes: uint64(len(data)), MaxOperationsPerFile: 1, MaxRetainedEntries: 0}, want: storageleveldbwaltailrestore.ErrRetainedEntryLimit},
	} {
		t.Run(tc.name, func(t *testing.T) {
			active := &memoryFile{data: bytes.Clone(data)}
			db, receipt, err := OpenWithWALBudget(&trackedDirectory{MapFS: fixture(t)}, func(string) (fs.File, error) { return active, nil }, testLimits(), tc.budget)
			if !errors.Is(err, tc.want) || db.state != nil || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects {
				t.Fatalf("%s refusal=(%v,%+v,%v)", tc.name, db.state, receipt, err)
			}
			if active.stats != 1 || active.closed != 1 || active.reads == 0 || active.truncates != 0 || active.syncs != 0 {
				t.Fatalf("%s active stat/close/read/truncate/sync=%d/%d/%d/%d/%d", tc.name, active.stats, active.closed, active.reads, active.truncates, active.syncs)
			}
		})
	}
}

func TestOpenRootWithWALBudgetUsesSameRootAndExactActiveName(t *testing.T) {
	path := writeRootFixture(t)
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	budget := exactEmptyWALBudget(1)
	db, receipt, err := OpenRootWithWALBudget(root, testLimits(), budget)
	if err != nil || receipt.Stage != storageleveldbwaltailrestore.StageReady {
		_ = root.Close()
		t.Fatalf("OpenRootWithWALBudget=(%+v,%v)", receipt, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("root"), Value: []byte("bound")}}); err != nil {
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenLockedRootWithWALBudgetReleasesOnRefusalAndRetainsOnSuccess(t *testing.T) {
	requireLinuxLockProfile(t)
	path := writeRootFixture(t)
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	_, receipt, err := OpenLockedRootWithWALBudget(root, testLimits(), storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 0})
	if err != storageleveldbwalcatalogrecovery.ErrSelectedFileLimit || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects {
		_ = root.Close()
		t.Fatalf("locked refusal=(%+v,%v)", receipt, err)
	}
	if lock, lockErr := storageleveldbdirectorylock.Acquire(root); lockErr != nil {
		_ = root.Close()
		t.Fatalf("bounded refusal leaked lease: %v", lockErr)
	} else {
		_ = lock.Close()
	}

	db, receipt, err := OpenLockedRootWithWALBudget(root, testLimits(), exactEmptyWALBudget(1))
	if err != nil || receipt.Stage != storageleveldbwaltailrestore.StageReady {
		_ = root.Close()
		t.Fatalf("locked exact open=(%+v,%v)", receipt, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	contender, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	if _, _, err := OpenLockedRootWithWALBudget(contender, testLimits(), exactEmptyWALBudget(1)); !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		_ = contender.Close()
		t.Fatalf("bounded DB did not retain lease: %v", err)
	}
	if err := contender.Close(); err != nil {
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	after, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	lock, err := storageleveldbdirectorylock.Acquire(after)
	if err != nil {
		_ = after.Close()
		t.Fatalf("bounded DB close did not release lease: %v", err)
	}
	_ = lock.Close()
	_ = after.Close()
}

func FuzzOpenWithWALBudgetBoundedPrefixActive(f *testing.F) {
	f.Add(uint8(0), []byte("value"))
	f.Add(uint8(1), []byte{})
	f.Add(uint8(2), []byte("file"))
	f.Add(uint8(3), []byte("total"))
	f.Add(uint8(4), []byte("operations"))
	f.Add(uint8(5), []byte("retained"))
	f.Fuzz(func(t *testing.T, mode uint8, value []byte) {
		if len(value) > 48 {
			value = value[:48]
		}
		prefix := encodePutFrame(t, 1, "prefix", value)
		activeData := encodePutFrame(t, 2, "active", value)
		budget := storageleveldbwalcatalogrecovery.Budget{
			MaxSelectedFiles:     2,
			MaxFileBytes:         uint64(max(len(prefix), len(activeData))),
			MaxTotalBytes:        uint64(len(prefix) + len(activeData)),
			MaxOperationsPerFile: 1,
			MaxRetainedEntries:   2,
		}
		switch mode % 6 {
		case 1:
			budget.MaxSelectedFiles = 1
		case 2:
			budget.MaxFileBytes--
		case 3:
			budget.MaxTotalBytes--
		case 4:
			budget.MaxOperationsPerFile = 0
		case 5:
			budget.MaxRetainedEntries = 1
		}
		directory := budgetWALDirectory(t, prefix, activeData)
		active := &memoryFile{data: bytes.Clone(activeData)}
		activeOpens := 0
		db, receipt, err := OpenWithWALBudget(directory, func(name string) (fs.File, error) {
			activeOpens++
			if name != "000003.log" {
				t.Fatalf("active name=%q", name)
			}
			return active, nil
		}, testLimits(), budget)
		if err != nil {
			if db.state != nil || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects {
				t.Fatalf("refusal exposed state/effect receipt: state=%v receipt=%+v err=%v", db.state, receipt, err)
			}
			var fileError *storageleveldbwalcatalogrecovery.FileError
			switch mode % 6 {
			case 1:
				if err != storageleveldbwalcatalogrecovery.ErrSelectedFileLimit || activeOpens != 0 {
					t.Fatalf("selected-file model: opens=%d err=%v", activeOpens, err)
				}
			case 2:
				if !errors.As(err, &fileError) || fileError.Err != storageleveldbwalcatalogrecovery.ErrFileByteLimit || activeOpens != 0 || active.reads != 0 {
					t.Fatalf("per-file byte model: opens=%d err=%v", activeOpens, err)
				}
			case 3:
				if !errors.As(err, &fileError) || fileError.Err != storageleveldbwalcatalogrecovery.ErrTotalByteLimit || activeOpens != 1 || active.stats != 1 || active.reads != 0 {
					t.Fatalf("aggregate byte model: opens=%d err=%v", activeOpens, err)
				}
			case 4:
				if !errors.As(err, &fileError) || fileError.Log.Name != "000001.log" || fileError.Stage != storageleveldbwalcatalogrecovery.StageReplay || fileError.Err != storageleveldbwalfilerecovery.ErrEntryLimit || activeOpens != 0 {
					t.Fatalf("operation model: opens=%d err=%v", activeOpens, err)
				}
			case 5:
				if err != storageleveldbwaltailrestore.ErrRetainedEntryLimit || activeOpens != 1 || active.stats != 1 || active.reads == 0 || active.truncates != 0 || active.syncs != 0 {
					t.Fatalf("retained-entry model: opens=%d err=%v", activeOpens, err)
				}
			default:
				t.Fatalf("exact-budget fuzz case refused: opens=%d err=%v", activeOpens, err)
			}
			return
		}
		if mode%6 != 0 || activeOpens != 1 {
			t.Fatalf("unexpected fuzz admission: mode=%d active opens=%d", mode, activeOpens)
		}
		if receipt.Stage != storageleveldbwaltailrestore.StageReady || db.state == nil {
			t.Fatalf("admission=(state=%v receipt=%+v)", db.state, receipt)
		}
		for _, want := range []struct {
			key      string
			sequence uint64
		}{{key: "prefix", sequence: 1}, {key: "active", sequence: 2}} {
			got, getErr := db.Get([]byte(want.key))
			if getErr != nil || got.Point.Kind != storageleveldbtablepoint.Value || got.Point.Sequence != want.sequence || !bytes.Equal(got.Point.Value, value) {
				t.Fatalf("Get(%q)=(%+v,%v), want Value at sequence %d", want.key, got, getErr, want.sequence)
			}
		}
		if err := db.Close(); err != nil {
			t.Fatal(err)
		}
	})
}

func fixture(t *testing.T) fstest.MapFS {
	return fixtureWithTable(t, false)
}

func fixtureWithTable(t *testing.T, withTable bool) fstest.MapFS {
	t.Helper()
	editValue := storageleveldbversionedit.Edit{Comparator: storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("leveldb.BytewiseComparator")}, LogNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 3}, NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9}, LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: 0}}
	if withTable {
		editValue.NewFiles = []storageleveldbversionedit.NewFile{{Level: 0, Number: 4, FileSize: 74, Smallest: testInternalKey("a"), Largest: testInternalKey("z")}}
	}
	edit, err := storageleveldbversionedit.Encode(editValue, 4096, 1024)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, edit)
	if err != nil {
		t.Fatal(err)
	}
	files := fstest.MapFS{"CURRENT": &fstest.MapFile{Data: []byte("MANIFEST-7\n")}, "MANIFEST-7": &fstest.MapFile{Data: frame}, "000003.log": &fstest.MapFile{Data: nil}}
	if withTable {
		meta, _ := storagesstrestartblock.Encode(nil, 1)
		metaFrame, _ := storagesstblocktrailer.Encode(meta)
		indexPayload, _ := storagessttableindex.Encode(nil)
		indexFrame, _ := storagesstblocktrailer.Encode(indexPayload)
		indexOffset := uint64(len(metaFrame))
		footer, _ := storagessttablefooter.Encode(storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: 0, Size: uint64(len(meta))}, Index: storagesstblockhandle.Handle{Offset: indexOffset, Size: uint64(len(indexPayload))}})
		table := append(metaFrame, indexFrame...)
		table = append(table, footer...)
		files["000004.ldb"] = &fstest.MapFile{Data: table}
	}
	return files
}

func testInternalKey(user string) []byte {
	key := append([]byte(user), make([]byte, 8)...)
	binary.LittleEndian.PutUint64(key[len(user):], 1)
	return key
}

func writeRootFixture(t *testing.T) string {
	t.Helper()
	path := t.TempDir()
	for name, file := range fixture(t) {
		if err := os.WriteFile(filepath.Join(path, name), file.Data, 0600); err != nil {
			t.Fatal(err)
		}
	}
	return path
}

func requireLinuxLockProfile(t *testing.T) {
	t.Helper()
	if runtime.GOOS != "linux" {
		t.Skip("directory lock profile is Linux only")
	}
}
func testLimits() storageleveldbdirectoryrecovery.Limits {
	return storageleveldbdirectoryrecovery.Limits{Manifest: storageleveldbheldversionrecovery.Limits{MaxRecordBytes: 4096, MaxEntries: 64, MaxFieldBytes: 1024}, WAL: storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 4096, MaxOperations: 64, MaxFieldBytes: 1024}}
}

func encodePutFrame(t *testing.T, sequence uint64, key string, value []byte) []byte {
	t.Helper()
	batch, err := storageleveldbwritebatch.Encode(storageleveldbwritebatch.Batch{
		Sequence:   sequence,
		Operations: []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte(key), Value: bytes.Clone(value)}},
	}, 64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, batch)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func budgetWALDirectory(t *testing.T, prefix, active []byte) *trackedDirectory {
	t.Helper()
	editValue := storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("leveldb.BytewiseComparator")},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 1},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 0},
	}
	edit, err := storageleveldbversionedit.Encode(editValue, 4096, 1024)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, edit)
	if err != nil {
		t.Fatal(err)
	}
	return &trackedDirectory{MapFS: fstest.MapFS{
		"CURRENT":    &fstest.MapFile{Data: []byte("MANIFEST-7\n")},
		"MANIFEST-7": &fstest.MapFile{Data: frame},
		"000001.log": &fstest.MapFile{Data: bytes.Clone(prefix)},
		"000003.log": &fstest.MapFile{Data: bytes.Clone(active)},
	}}
}

func exactEmptyWALBudget(files uint64) storageleveldbwalcatalogrecovery.Budget {
	return storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: files}
}

func TestZeroAndNilDBLifecycle(t *testing.T) {
	var zero DB
	if _, err := zero.Get(nil); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("zero Get=%v", err)
	}
	if _, err := zero.Write(nil); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("zero Write=%v", err)
	}
	if err := zero.Close(); err != nil {
		t.Fatalf("zero Close=%v", err)
	}
}

func TestOpenRefusalAndCopiedOwnerClose(t *testing.T) {
	if _, _, err := Open(nil, nil, testLimits()); !errors.Is(err, ErrNilDirectory) {
		t.Fatalf("nil Open error=%v", err)
	}
	if _, _, err := OpenRoot(nil, testLimits()); !errors.Is(err, ErrNilDirectory) {
		t.Fatalf("nil OpenRoot error=%v", err)
	}
	broken := fixture(t)
	broken["CURRENT"] = &fstest.MapFile{Data: []byte("MISSING\n")}
	if _, _, err := Open(broken, nil, testLimits()); err == nil {
		t.Fatal("Open accepted a missing manifest")
	}
	active := &memoryFile{}
	db, _, err := Open(fixture(t), func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	copyOwner := db
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := copyOwner.Close(); err != nil {
		t.Fatal(err)
	}
	if active.closed != 1 {
		t.Fatalf("shared descriptor closes=%d", active.closed)
	}
	if _, err := copyOwner.Get(nil); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed Get=%v", err)
	}
	if _, err := copyOwner.Write(nil); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed Write=%v", err)
	}
	if _, err := copyOwner.LastSequence(); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("closed LastSequence=%v", err)
	}
}

func TestTableRefusalPreventsWritableWALOpen(t *testing.T) {
	failure := errors.New("table open refused")
	dir := &trackedDirectory{MapFS: fixtureWithTable(t, true), tableErr: failure}
	walOpens := 0
	_, _, err := Open(dir, func(string) (fs.File, error) { walOpens++; return nil, nil }, testLimits())
	if err != failure {
		t.Fatalf("Open error=%v", err)
	}
	if walOpens != 0 || dir.tableOpens != 1 {
		t.Fatalf("table opens=%d WAL opens=%d", dir.tableOpens, walOpens)
	}
}

func TestWALOpenRefusalClosesPreviouslyHeldTable(t *testing.T) {
	failure := errors.New("writable WAL open refused")
	table := &trackedTableFile{}
	mapfs := fixtureWithTable(t, true)
	table.data = mapfs["000004.ldb"].Data
	dir := &trackedDirectory{MapFS: mapfs, table: table}
	walOpens := 0
	_, _, err := Open(dir, func(string) (fs.File, error) { walOpens++; return nil, failure }, testLimits())
	if err != failure {
		t.Fatalf("Open error=%v", err)
	}
	if walOpens != 1 || dir.tableOpens != 1 || table.closed != 1 {
		t.Fatalf("open counts WAL=%d table=%d", walOpens, dir.tableOpens)
	}
}

func TestExistingDirectoryPutDeleteAndReopen(t *testing.T) {
	directory := fixture(t)
	active := &memoryFile{}
	db, receipt, err := Open(directory, func(name string) (fs.File, error) {
		if name != "000003.log" {
			t.Fatalf("opened %q", name)
		}
		return active, nil
	}, testLimits())
	if err != nil || receipt.Stage == 0 {
		t.Fatalf("Open=(%+v,%v)", receipt, err)
	}
	if sequence, err := db.LastSequence(); err != nil || sequence != 0 {
		t.Fatalf("initial sequence=%d err=%v", sequence, err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}}); err != nil {
		t.Fatal(err)
	}
	got, err := db.Get([]byte("k"))
	if err != nil || got.Point.Sequence != 1 || string(got.Point.Value) != "v" {
		t.Fatalf("put get=%+v err=%v", got, err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Delete, Key: []byte("k")}}); err != nil {
		t.Fatal(err)
	}
	got, err = db.Get([]byte("k"))
	if err != nil || got.Point.Kind != storageleveldbtablepoint.Deleted || got.Point.Sequence != 2 {
		t.Fatalf("delete get=%+v err=%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if active.closed != 1 {
		t.Fatalf("active closes=%d", active.closed)
	}
}

func TestPublicReadsSeeOldViewDuringSyncThenPublishedBatch(t *testing.T) {
	active := &memoryFile{}
	db, _, err := Open(fixture(t), func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	entered, release := active.armSync(nil)
	writeDone := make(chan error, 1)
	go func() {
		_, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}})
		writeDone <- err
	}()
	select {
	case <-entered:
	case <-time.After(2 * time.Second):
		t.Fatal("Write did not reach Sync")
	}
	readDone := make(chan error, 1)
	go func() {
		got, err := db.Get([]byte("k"))
		if err == nil && got.Point.Kind != 0 {
			err = errors.New("unacknowledged key became visible")
		}
		seq, seqErr := db.LastSequence()
		if err == nil {
			err = seqErr
		}
		if err == nil && seq != 0 {
			err = errors.New("unacknowledged sequence became visible")
		}
		readDone <- err
	}()
	select {
	case err := <-readDone:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("public read waited for Sync")
	}
	close(release)
	if err := <-writeDone; err != nil {
		t.Fatal(err)
	}
	got, err := db.Get([]byte("k"))
	if err != nil || got.Point.Sequence != 1 || string(got.Point.Value) != "v" {
		t.Fatalf("published get=%+v err=%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestSyncErrorLeavesPublicViewUnpublished(t *testing.T) {
	failure := errors.New("sync acknowledgement lost")
	active := &memoryFile{}
	db, _, err := Open(fixture(t), func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	active.armSync(failure)
	_, gotErr := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}})
	if gotErr != failure {
		t.Fatalf("Write error=%v, want exact error", gotErr)
	}
	got, err := db.Get([]byte("k"))
	if err != nil || got.Point.Kind != 0 {
		t.Fatalf("failed key visible: %+v err=%v", got, err)
	}
	if sequence, err := db.LastSequence(); err != nil || sequence != 0 {
		t.Fatalf("sequence=%d err=%v", sequence, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestSyncErrorAfterPhysicalSyncIsRecoveredOnColdOpen(t *testing.T) {
	path := t.TempDir()
	for name, file := range fixture(t) {
		if err := os.WriteFile(filepath.Join(path, name), file.Data, 0600); err != nil {
			t.Fatal(err)
		}
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	failure := errors.New("sync acknowledgement lost after physical sync")
	var scripted *syncAfterDurableFile
	db, _, err := Open(rootDirectory{root: root}, func(name string) (fs.File, error) {
		file, err := root.OpenFile(name, os.O_RDWR, 0)
		if err != nil {
			return nil, err
		}
		scripted = &syncAfterDurableFile{File: file, err: failure}
		return scripted, nil
	}, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	scripted.armed = true
	_, writeErr := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("durable"), Value: []byte("yes")}})
	if writeErr != failure {
		t.Fatalf("Write error=%v", writeErr)
	}
	if got, err := db.Get([]byte("durable")); err != nil || got.Point.Kind != 0 {
		t.Fatalf("failed key visible before reopen: %+v err=%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	root, err = os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	recovered, _, err := OpenRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	got, err := recovered.Get([]byte("durable"))
	if err != nil || string(got.Point.Value) != "yes" || got.Point.Sequence != 1 {
		t.Fatalf("cold recovered=%+v err=%v", got, err)
	}
	if sequence, err := recovered.LastSequence(); err != nil || sequence != 1 {
		t.Fatalf("cold sequence=%d err=%v", sequence, err)
	}
	if err := recovered.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenLockedRootWithRecoveryBudgetCountsLockAndRetainsLease(t *testing.T) {
	requireLinuxLockProfile(t)
	path := writeRootFixture(t)
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = root.Close() })
	_, zeroReceipt, zeroErr := OpenLockedRootWithRecoveryBudget(root, testLimits(), 0, exactEmptyWALBudget(1))
	if !errors.Is(zeroErr, storageboundeddirectorylisting.ErrEntryLimit) || zeroReceipt != (storageleveldbwaltailrestore.Receipt{}) {
		t.Fatalf("zero cap=(%+v,%v), want entry-limit refusal", zeroReceipt, zeroErr)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatalf("zero-cap refusal leaked lease: %v", err)
	}
	_ = lease.Close()
	// The fixture has CURRENT, one manifest, and one WAL. Acquire creates
	// LOCK before discovery, so the exact cap is four entries.
	_, receipt, err := OpenLockedRootWithRecoveryBudget(root, testLimits(), 3, exactEmptyWALBudget(1))
	if !errors.Is(err, storageboundeddirectorylisting.ErrEntryLimit) || receipt != (storageleveldbwaltailrestore.Receipt{}) {
		t.Fatalf("one-under cap=(%+v,%v), want entry-limit refusal", receipt, err)
	}
	lease, err = storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatalf("entry-limit refusal leaked lease: %v", err)
	}
	_ = lease.Close()

	db, receipt, err := OpenLockedRootWithRecoveryBudget(root, testLimits(), 4, exactEmptyWALBudget(1))
	if err != nil || receipt.Stage != storageleveldbwaltailrestore.StageReady {
		t.Fatalf("exact cap=(%+v,%v)", receipt, err)
	}
	t.Cleanup(func() { _ = db.Close() })
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	contender, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = contender.Close() })
	if unexpected, err := storageleveldbdirectorylock.Acquire(contender); !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		if err == nil {
			_ = unexpected.Close()
		}
		t.Fatalf("successful bounded DB did not retain lease: %v", err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	lease, err = storageleveldbdirectorylock.Acquire(contender)
	if err != nil {
		t.Fatalf("DB close did not release lease: %v", err)
	}
	_ = lease.Close()
	_ = contender.Close()
}

func TestLockedDiscoveryCallbackPreservesErrorAndReleasesLease(t *testing.T) {
	requireLinuxLockProfile(t)
	path := writeRootFixture(t)
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = root.Close() })
	original := errors.New("raw listing failure")
	_, receipt, err := openLockedRootWithDiscovery(root, func() (DB, storageleveldbwaltailrestore.Receipt, error) {
		return DB{}, storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}, original
	})
	if err != original || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects {
		t.Fatalf("callback failure=(%+v,%v), want exact error and receipt", receipt, err)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatalf("callback refusal leaked lease: %v", err)
	}
	_ = lease.Close()
}

func TestOpenLockedRootOwnsLeaseAcrossRootCloseAndReopen(t *testing.T) {
	requireLinuxLockProfile(t)
	path := writeRootFixture(t)
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, receipt, err := OpenLockedRoot(root, testLimits())
	if err != nil || receipt.Stage == 0 {
		t.Fatalf("OpenLockedRoot=(%+v,%v)", receipt, err)
	}
	copyOwner := db
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("owner"), Value: []byte("held")}}); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	contenderRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := storageleveldbdirectorylock.Acquire(contenderRoot); !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("lease after root close: %v", err)
	}
	if err := copyOwner.Close(); err != nil {
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	lease, err := storageleveldbdirectorylock.Acquire(contenderRoot)
	if err != nil {
		t.Fatalf("lease not released after DB close: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := contenderRoot.Close(); err != nil {
		t.Fatal(err)
	}
	root, err = os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	reopened, _, err := OpenLockedRoot(root, testLimits())
	if err != nil {
		t.Fatalf("reopen: %v", err)
	}
	got, err := reopened.Get([]byte("owner"))
	if err != nil || string(got.Point.Value) != "held" || got.Point.Sequence != 1 {
		t.Fatalf("reopened get=%+v err=%v", got, err)
	}
	if err := reopened.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestLockContentionPrecedesMalformedCurrent(t *testing.T) {
	requireLinuxLockProfile(t)
	path := writeRootFixture(t)
	if err := os.WriteFile(filepath.Join(path, "CURRENT"), []byte("MISSING\n"), 0600); err != nil {
		t.Fatal(err)
	}
	externalRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	external, err := storageleveldbdirectorylock.Acquire(externalRoot)
	if err != nil {
		t.Fatal(err)
	}
	contenderRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, receipt, err := OpenLockedRoot(contenderRoot, testLimits())
	if db.state != nil || receipt != (storageleveldbwaltailrestore.Receipt{}) {
		t.Fatalf("contended open published DB/receipt: state=%v receipt=%+v", db.state, receipt)
	}
	if !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("contended malformed open error=%v", err)
	}
	_ = contenderRoot.Close()
	if closeErr := external.Close(); closeErr != nil {
		t.Fatal(closeErr)
	}
	_ = externalRoot.Close()
}

func TestFailedLockedOpenReleasesLease(t *testing.T) {
	requireLinuxLockProfile(t)
	path := writeRootFixture(t)
	if err := os.WriteFile(filepath.Join(path, "CURRENT"), []byte("MISSING\n"), 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	_, _, lowerErr := OpenRoot(root, testLimits())
	if lowerErr == nil {
		t.Fatal("malformed CURRENT accepted by ordinary OpenRoot")
	}
	if db, _, err := OpenLockedRoot(root, testLimits()); err == nil || db.state != nil {
		t.Fatalf("malformed locked open=(%v,%v)", db.state, err)
	} else if err != lowerErr {
		t.Fatalf("failed OpenLockedRoot error=%v, want exact lower error %v", err, lowerErr)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatalf("failed OpenLockedRoot leaked lock: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestLegacyOpenRootDoesNotAcquireKernelLease(t *testing.T) {
	requireLinuxLockProfile(t)
	path := writeRootFixture(t)
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := OpenRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	otherRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	lease, err := storageleveldbdirectorylock.Acquire(otherRoot)
	if err != nil {
		t.Fatalf("legacy OpenRoot unexpectedly acquired LOCK: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
	_ = otherRoot.Close()
}

func TestCloseReleasesDirectoryLeaseAfterTableCloseError(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatal(err)
	}
	failure := errors.New("table close failed")
	table := &trackedTableFile{memoryFile: memoryFile{data: fixtureWithTable(t, true)["000004.ldb"].Data, closeErr: failure}, closeEntered: make(chan struct{}), closeRelease: make(chan struct{})}
	dir := &trackedDirectory{MapFS: fixtureWithTable(t, true), table: table}
	db, _, err := Open(dir, func(string) (fs.File, error) { return &memoryFile{}, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	db.state.directoryLease = lease
	closeDone := make(chan error, 1)
	go func() { closeDone <- db.Close() }()
	select {
	case <-table.closeEntered:
	case <-time.After(2 * time.Second):
		t.Fatal("table Close not reached")
	}
	contender, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := storageleveldbdirectorylock.Acquire(contender); !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("lease released before table close completed: %v", err)
	}
	close(table.closeRelease)
	if err := <-closeDone; err != failure {
		t.Fatalf("Close error=%v, want first table close error", err)
	}
	newLease, err := storageleveldbdirectorylock.Acquire(contender)
	if err != nil {
		t.Fatalf("lock not released after table close refusal: %v", err)
	}
	if err := newLease.Close(); err != nil {
		t.Fatal(err)
	}
	_ = contender.Close()
	_ = root.Close()
}

func TestCloseReleasesDirectoryLeaseAfterWALCloseError(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatal(err)
	}
	failure := errors.New("WAL close failed")
	active := &memoryFile{closeErr: failure}
	db, _, err := Open(fixture(t), func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	db.state.directoryLease = lease
	if err := db.Close(); err != failure {
		t.Fatalf("Close error=%v, want original WAL close error", err)
	}
	contender, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	newLease, err := storageleveldbdirectorylock.Acquire(contender)
	if err != nil {
		t.Fatalf("lease retained after WAL close refusal: %v", err)
	}
	if err := newLease.Close(); err != nil {
		t.Fatal(err)
	}
	_ = contender.Close()
	_ = root.Close()
}

func TestCreateLockedRootPublishesThenReopensWritableDatabase(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, receipt, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatalf("CreateLockedRoot=(%+v,%v)", receipt, err)
	}
	if receipt.Bootstrap.Stage != storageleveldbbootstrappublish.StageComplete {
		t.Fatalf("bootstrap receipt=%+v", receipt.Bootstrap)
	}
	contenderRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	contenderLease, lockErr := storageleveldbdirectorylock.Acquire(contenderRoot)
	if lockErr == nil {
		_ = contenderLease.Close()
		t.Fatal("CreateLockedRoot live DB did not retain its lease")
	}
	if !errors.Is(lockErr, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("CreateLockedRoot live lease check=%v", lockErr)
	}
	if err := contenderRoot.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("from-create"), Value: []byte("durable")}}); err != nil {
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	root, err = os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	reopened, reopenReceipt, err := OpenLockedRoot(root, testLimits())
	if err != nil {
		t.Fatalf("OpenLockedRoot after create: receipt=%+v err=%v", reopenReceipt, err)
	}
	got, err := reopened.Get([]byte("from-create"))
	if err != nil || string(got.Point.Value) != "durable" || got.Point.Sequence != 1 {
		t.Fatalf("reopened Get=%+v err=%v", got, err)
	}
	if err := reopened.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRetryLockedRootOwnsSessionAfterBorrowedRootClose(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, receipt, err := RetryLockedRoot(root, testLimits())
	if err != nil || db.state == nil {
		t.Fatalf("RetryLockedRoot=(%v,%+v,%v)", db.state, receipt, err)
	}
	if !receipt.Bootstrap.ReadyForOpen || !receipt.Bootstrap.CurrentPublished {
		t.Fatalf("bootstrap receipt=%+v", receipt.Bootstrap)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("retained-key"), Value: []byte("retained-value")}}); err != nil {
		t.Fatal(err)
	}
	got, err := db.Get([]byte("retained-key"))
	if err != nil || string(got.Point.Value) != "retained-value" || got.Point.Sequence != 1 {
		t.Fatalf("Get=%+v err=%v", got, err)
	}
	contender, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	lease, err := storageleveldbdirectorylock.Acquire(contender)
	if err == nil {
		_ = lease.Close()
		t.Fatal("RetryLockedRoot DB did not adopt returned assessment session")
	}
	if !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("contender error=%v, want ErrBusy", err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	lease, err = storageleveldbdirectorylock.Acquire(contender)
	if err != nil {
		t.Fatalf("DB.Close did not release retained session: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := contender.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRetryLockedRootContentionPrecedesBootstrapEffects(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	ownerRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	owner, err := storageleveldbdirectorylock.Acquire(ownerRoot)
	if err != nil {
		t.Fatal(err)
	}
	contenderRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, receipt, err := RetryLockedRoot(contenderRoot, testLimits())
	if db.state != nil || receipt.Bootstrap.Projection != 0 || receipt.Bootstrap.CompletedActions != 0 || !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("contended retry=(%v,%+v,%v)", db.state, receipt, err)
	}
	for _, name := range []string{"CURRENT", "MANIFEST-000001", "000002.log", "000001.dbtmp"} {
		if _, err := os.Lstat(filepath.Join(path, name)); !errors.Is(err, os.ErrNotExist) {
			t.Fatalf("contention created %s: %v", name, err)
		}
	}
	if err := contenderRoot.Close(); err != nil {
		t.Fatal(err)
	}
	if err := owner.Close(); err != nil {
		t.Fatal(err)
	}
	if err := ownerRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRetryLockedRootWALRefusalKeepsBootstrapReceiptAndReleasesSession(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	limits := testLimits()
	limits.WAL.MaxOperations = -1
	db, receipt, err := RetryLockedRoot(root, limits)
	if db.state != nil || err != storageleveldbwritebatch.ErrInvalidOperationLimit {
		t.Fatalf("invalid WAL retry=(%v,%+v,%v)", db.state, receipt, err)
	}
	if !receipt.Bootstrap.ReadyForOpen || !receipt.Bootstrap.CurrentPublished {
		t.Fatalf("completed bootstrap receipt was lost: %+v", receipt)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatalf("post-recovery refusal leaked retained session: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	recovered, _, err := OpenLockedRoot(root, testLimits())
	if err != nil {
		t.Fatalf("normal open after scoped refusal: %v", err)
	}
	if err := recovered.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRetryLockedRootNilRootUsesDirectoryLockSentinel(t *testing.T) {
	if _, _, err := RetryLockedRoot(nil, testLimits()); err != storageleveldbdirectorylock.ErrNilRoot {
		t.Fatalf("nil root error=%v", err)
	}
}

func TestCreateLockedRootRefusesExistingNameAndReleasesLease(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	existing := []byte("preserve existing bytes")
	if err := os.WriteFile(filepath.Join(path, "MANIFEST-000001"), existing, 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, receipt, err := CreateLockedRoot(root, testLimits())
	if db.state != nil || err == nil {
		t.Fatalf("CreateLockedRoot=(%v,%+v,%v)", db.state, receipt, err)
	}
	var reserved *storageleveldbbootstrappublish.ReservedNameError
	if !errors.As(err, &reserved) || reserved.Name != "MANIFEST-000001" {
		t.Fatalf("error=%v, want exact reserved manifest error", err)
	}
	if receipt.Bootstrap.Stage != storageleveldbbootstrappublish.StageNoEffects || receipt.Bootstrap.FailureEffect != storageleveldbbootstrappublish.EffectCheckReservedName {
		t.Fatalf("refusal receipt=%+v", receipt.Bootstrap)
	}
	got, readErr := os.ReadFile(filepath.Join(path, "MANIFEST-000001"))
	if readErr != nil || !bytes.Equal(got, existing) {
		t.Fatalf("existing manifest=%q err=%v", got, readErr)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatalf("failed create leaked LOCK: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCreateLockedRootContentionPrecedesReservedNameChecks(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	existing := []byte("preserve under contention")
	if err := os.WriteFile(filepath.Join(path, "MANIFEST-000001"), existing, 0600); err != nil {
		t.Fatal(err)
	}
	ownerRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	owner, err := storageleveldbdirectorylock.Acquire(ownerRoot)
	if err != nil {
		t.Fatal(err)
	}
	contenderRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, receipt, err := CreateLockedRoot(contenderRoot, testLimits())
	if db.state != nil || receipt != (CreateReceipt{}) || !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("contended create=(%v,%+v,%v)", db.state, receipt, err)
	}
	got, readErr := os.ReadFile(filepath.Join(path, "MANIFEST-000001"))
	if readErr != nil || !bytes.Equal(got, existing) {
		t.Fatalf("manifest after contention=%q err=%v", got, readErr)
	}
	entries, err := os.ReadDir(path)
	if err != nil || len(entries) != 2 {
		t.Fatalf("entries after contention=%v err=%v", entries, err)
	}
	if err := contenderRoot.Close(); err != nil {
		t.Fatal(err)
	}
	if err := owner.Close(); err != nil {
		t.Fatal(err)
	}
	if err := ownerRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCreateLockedRootRecoveryRefusalRetainsBootstrapReceiptAndReleasesLease(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	limits := testLimits()
	limits.WAL.MaxOperations = -1
	db, receipt, err := CreateLockedRoot(root, limits)
	if db.state != nil || err != storageleveldbwritebatch.ErrInvalidOperationLimit {
		t.Fatalf("invalid WAL limits create=(%v,%+v,%v)", db.state, receipt, err)
	}
	if receipt.Bootstrap.Stage != storageleveldbbootstrappublish.StageComplete || receipt.Recovery != (storageleveldbwaltailrestore.Receipt{}) {
		t.Fatalf("refused recovery receipt=%+v", receipt)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatalf("recovery refusal leaked LOCK: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	recovered, _, err := OpenLockedRoot(root, testLimits())
	if err != nil {
		t.Fatalf("normally configured open after recovery refusal: %v", err)
	}
	if err := recovered.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCreateLockedRootRefusesValidOrphanWALWithoutEffects(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	batch, err := storageleveldbwritebatch.Encode(storageleveldbwritebatch.Batch{
		Sequence:   1,
		Operations: []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("orphan-key"), Value: []byte("old-value")}},
	}, 4, 128)
	if err != nil {
		t.Fatal(err)
	}
	orphan, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, batch)
	if err != nil {
		t.Fatal(err)
	}
	const orphanName = "000007.log"
	if err := os.WriteFile(filepath.Join(path, orphanName), orphan, 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, receipt, err := CreateLockedRoot(root, testLimits())
	if db.state != nil || receipt != (CreateReceipt{}) {
		t.Fatalf("orphan refusal returned state/receipt: %v %+v", db.state, receipt)
	}
	var existing *ExistingDirectoryEntryError
	if !errors.As(err, &existing) || existing.Name != orphanName || !errors.Is(err, ErrDirectoryNotEmpty) {
		t.Fatalf("orphan error=%v, want typed nonempty refusal for %s", err, orphanName)
	}
	gotOrphan, readErr := os.ReadFile(filepath.Join(path, orphanName))
	if readErr != nil || !bytes.Equal(gotOrphan, orphan) {
		t.Fatalf("orphan WAL changed: equal=%t err=%v", bytes.Equal(gotOrphan, orphan), readErr)
	}
	for _, name := range []string{"CURRENT", "MANIFEST-000001", "000002.log", "000001.dbtmp"} {
		if _, err := os.Lstat(filepath.Join(path, name)); !errors.Is(err, os.ErrNotExist) {
			t.Fatalf("bootstrap name %s appeared: %v", name, err)
		}
	}
	entries, err := os.ReadDir(path)
	if err != nil || len(entries) != 2 {
		t.Fatalf("directory entries after refusal=%v err=%v", entries, err)
	}
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		t.Fatalf("orphan refusal leaked lease: %v", err)
	}
	if err := lease.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

type noEffectRotationDirectory struct{ creates int }

func (directory *noEffectRotationDirectory) CreateExclusive(string) (storageleveldbwalprepare.File, error) {
	directory.creates++
	return nil, errors.New("unexpected create")
}
func (*noEffectRotationDirectory) Sync() error            { return nil }
func (*noEffectRotationDirectory) RemoveWAL(string) error { return fs.ErrNotExist }
func (*noEffectRotationDirectory) Close() error           { return nil }

func TestOpenSeedsRotationCursorFromSingleFullDirectoryListing(t *testing.T) {
	directory := fixture(t)
	directory["000011.dbtmp"] = &fstest.MapFile{Data: []byte("unbound")}
	observed := &observedDirectory{MapFS: directory}
	active := &memoryFile{}
	db, _, err := Open(observed, func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if observed.listingCalls != 1 {
		t.Fatalf("directory listings=%d, want one", observed.listingCalls)
	}
	if got := db.state.fileCursor.Next(); got != 12 {
		t.Fatalf("next file number=%d, want 12 after unbound numeric temp", got)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

type observedDirectory struct {
	fstest.MapFS
	listingCalls int
}

func (directory *observedDirectory) ReadDir(name string) ([]fs.DirEntry, error) {
	directory.listingCalls++
	return directory.MapFS.ReadDir(name)
}

func TestRotationUnavailableLeavesOrdinaryOpenWriterUsable(t *testing.T) {
	active := &memoryFile{}
	db, _, err := Open(fixture(t), func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if receipt, err := db.RotateWAL(); err != ErrRotationUnavailable || receipt.Installed || receipt.Preparation.CreateAttempted {
		t.Fatalf("unlocked RotateWAL=(%+v,%v), want no-effect unavailable", receipt, err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("still-writable"), Value: []byte("yes")}}); err != nil {
		t.Fatalf("write after unavailable rotation: %v", err)
	}
	if got, err := db.Get([]byte("still-writable")); err != nil || string(got.Point.Value) != "yes" {
		t.Fatalf("Get after unavailable rotation=%+v err=%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRotateWALKeepsOldAndNewDataVisibleAndColdRecoverable(t *testing.T) {
	requireLinuxLockProfile(t)
	path := writeRootFixture(t)
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := OpenLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Put, Key: []byte("old"), Value: []byte("kept")},
		{Kind: storageleveldbwritebatch.Put, Key: []byte("removed"), Value: []byte("present")},
	}); err != nil {
		t.Fatal(err)
	}
	rotation, err := db.RotateWAL()
	if err != nil || !rotation.Installed || !rotation.Preparation.Ready || rotation.Preparation.WALName != "000010.log" {
		t.Fatalf("RotateWAL=(%+v,%v), want installed 000010.log", rotation, err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Delete, Key: []byte("removed")},
		{Kind: storageleveldbwritebatch.Put, Key: []byte("new"), Value: []byte("after")},
	}); err != nil {
		t.Fatal(err)
	}
	if got, err := db.Get([]byte("old")); err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "kept" {
		t.Fatalf("old WAL read=%+v err=%v", got, err)
	}
	if got, err := db.Get([]byte("removed")); err != nil || got.Point.Kind != storageleveldbtablepoint.Deleted {
		t.Fatalf("old/new tombstone read=%+v err=%v", got, err)
	}
	if got, err := db.Get([]byte("new")); err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "after" {
		t.Fatalf("new WAL read=%+v err=%v", got, err)
	}
	if _, err := db.RotateWAL(); err != storageleveldbwalrotationplan.ErrImmutablePending {
		t.Fatalf("second rotation error=%v, want pending immutable refusal", err)
	}
	if _, err := os.Stat(filepath.Join(path, "000011.log")); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("pending refusal created another WAL: %v", err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	root, err = os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	reopened, _, err := OpenLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	for key, want := range map[string]string{"old": "kept", "new": "after"} {
		got, err := reopened.Get([]byte(key))
		if err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != want {
			t.Fatalf("cold Get(%q)=%+v err=%v", key, got, err)
		}
	}
	if got, err := reopened.Get([]byte("removed")); err != nil || got.Point.Kind != storageleveldbtablepoint.Deleted {
		t.Fatalf("cold tombstone=%+v err=%v", got, err)
	}
	if sequence, err := reopened.LastSequence(); err != nil || sequence != 4 {
		t.Fatalf("cold sequence=%d err=%v, want 4", sequence, err)
	}
	if err := reopened.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRotateWALRejectsPoisonedWriterBeforeCreate(t *testing.T) {
	failure := errors.New("physical sync failed")
	active := &memoryFile{}
	db, _, err := Open(fixture(t), func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	active.armSync(failure)
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("poison"), Value: []byte("x")}}); err != failure {
		t.Fatalf("initial failed write=%v, want raw error", err)
	}
	device := &noEffectRotationDirectory{}
	db.state.rotationDir = device
	_, err = db.RotateWAL()
	if !errors.Is(err, storageleveldbheldwalwriter.ErrWriterPoisoned) {
		t.Fatalf("RotateWAL error=%v, want poisoned refusal", err)
	}
	if device.creates != 0 {
		t.Fatalf("poisoned rotation created %d files", device.creates)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenPreservesWriterWhenFileNumberSpaceIsExhausted(t *testing.T) {
	requireLinuxLockProfile(t)
	path := writeRootFixture(t)
	maxName := "MANIFEST-18446744073709551615"
	if err := os.WriteFile(filepath.Join(path, maxName), nil, 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := OpenLockedRoot(root, testLimits())
	if err != nil {
		t.Fatalf("OpenLockedRoot refused exhausted allocator: %v", err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("still-works"), Value: []byte("yes")}}); err != nil {
		t.Fatalf("Write with exhausted allocator: %v", err)
	}
	before, err := os.ReadDir(path)
	if err != nil {
		t.Fatal(err)
	}
	_, rotateErr := db.RotateWAL()
	if !errors.Is(rotateErr, storageleveldbfilenumberreservation.ErrExhausted) {
		t.Fatalf("RotateWAL error=%v, want allocator exhaustion", rotateErr)
	}
	after, err := os.ReadDir(path)
	if err != nil || !reflect.DeepEqual(entryNames(after), entryNames(before)) {
		t.Fatalf("exhausted rotation changed names: before=%q after=%q err=%v", entryNames(before), entryNames(after), err)
	}
	if got, err := db.Get([]byte("still-works")); err != nil || string(got.Point.Value) != "yes" {
		t.Fatalf("Get with exhausted allocator=%+v err=%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func entryNames(entries []os.DirEntry) []string {
	names := make([]string, len(entries))
	for index, entry := range entries {
		names[index] = entry.Name()
	}
	return names
}

type fakePreparedFile struct {
	closeErr   error
	closes     int
	syncErr    error
	failSyncAt int
	syncs      int
	size       int64
}

func (file *fakePreparedFile) Sync() error {
	file.syncs++
	if file.failSyncAt != 0 && file.syncs == file.failSyncAt {
		return file.syncErr
	}
	return nil
}
func (file *fakePreparedFile) Close() error {
	file.closes++
	return file.closeErr
}
func (file *fakePreparedFile) ReadAt([]byte, int64) (int, error)           { return 0, io.EOF }
func (file *fakePreparedFile) WriteAt(source []byte, _ int64) (int, error) { return len(source), nil }
func (file *fakePreparedFile) Truncate(size int64) error                   { file.size = size; return nil }
func (file *fakePreparedFile) Stat() (fs.FileInfo, error)                  { return memInfo{size: file.size}, nil }

type incompatiblePreparedFile struct {
	closeErr error
	closes   int
}

func (*incompatiblePreparedFile) Sync() error       { return nil }
func (file *incompatiblePreparedFile) Close() error { file.closes++; return file.closeErr }

type fakeRotationDirectory struct {
	file      storageleveldbwalprepare.File
	createErr error
	name      string
	syncs     int
}

func (directory *fakeRotationDirectory) CreateExclusive(name string) (storageleveldbwalprepare.File, error) {
	directory.name = name
	return directory.file, directory.createErr
}
func (directory *fakeRotationDirectory) Sync() error {
	directory.syncs++
	return nil
}
func (*fakeRotationDirectory) RemoveWAL(string) error { return nil }
func (*fakeRotationDirectory) Close() error           { return nil }

func TestRotateWALKeepsOldWriterOnActivationRefusalAndReportsCleanup(t *testing.T) {
	active := &memoryFile{}
	db, _, err := Open(fixture(t), func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	closeFailure := errors.New("prepared file cleanup refused")
	incompatible := &incompatiblePreparedFile{closeErr: closeFailure}
	device := &fakeRotationDirectory{file: incompatible}
	db.state.rotationDir = device
	receipt, rotateErr := db.RotateWAL()
	if rotateErr != ErrPreparedWALType || receipt.Installed || !receipt.Preparation.Ready || receipt.CleanupCloseError != closeFailure {
		t.Fatalf("RotateWAL=(%+v,%v), want ready preparation, no installation, typed file refusal and close error", receipt, rotateErr)
	}
	if device.name != "000010.log" || device.syncs != 1 || incompatible.closes != 1 {
		t.Fatalf("preparation effects name=%q directory syncs=%d closes=%d", device.name, device.syncs, incompatible.closes)
	}
	if db.state.wal.ActiveLog.Number != 3 || db.state.pending != nil || db.state.fileCursor.Next() != 11 {
		t.Fatalf("failed activation changed live WAL state: active=%+v pending=%v cursor=%d", db.state.wal.ActiveLog, db.state.pending, db.state.fileCursor.Next())
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("old-still-active"), Value: []byte("yes")}}); err != nil {
		t.Fatalf("old writer unusable after activation refusal: %v", err)
	}
	if got, err := db.Get([]byte("old-still-active")); err != nil || string(got.Point.Value) != "yes" {
		t.Fatalf("old writer read after activation refusal=%+v err=%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRotateWALWriterAttachmentSyncFailureKeepsOldAndReportsCleanup(t *testing.T) {
	active := &memoryFile{}
	db, _, err := Open(fixture(t), func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	syncFailure := errors.New("successor writer sync failed")
	closeFailure := errors.New("successor writer close failed")
	file := &fakePreparedFile{syncErr: syncFailure, failSyncAt: 2, closeErr: closeFailure}
	device := &fakeRotationDirectory{file: file}
	db.state.rotationDir = device
	receipt, rotateErr := db.RotateWAL()
	if rotateErr != syncFailure || !receipt.Preparation.Ready || receipt.Installed || receipt.CleanupCloseError != closeFailure {
		t.Fatalf("RotateWAL=(%+v,%v), want raw writer-sync error and separate close refusal", receipt, rotateErr)
	}
	if file.syncs != 2 || file.closes != 1 || db.state.wal.ActiveLog.Number != 3 || db.state.pending != nil {
		t.Fatalf("attachment failure syncs=%d closes=%d active=%d pending=%v", file.syncs, file.closes, db.state.wal.ActiveLog.Number, db.state.pending)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("old-active"), Value: []byte("yes")}}); err != nil {
		t.Fatalf("old writer failed after successor refusal: %v", err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRotateWALPreservesCreateErrorAndCleanupCloseError(t *testing.T) {
	active := &memoryFile{}
	db, _, err := Open(fixture(t), func(string) (fs.File, error) { return active, nil }, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	createFailure := errors.New("create reported failure after effect")
	closeFailure := errors.New("returned handle close failure")
	file := &fakePreparedFile{closeErr: closeFailure}
	device := &fakeRotationDirectory{file: file, createErr: createFailure}
	db.state.rotationDir = device
	receipt, rotateErr := db.RotateWAL()
	if rotateErr != createFailure || receipt.Preparation.CleanupCloseError != closeFailure || !receipt.Preparation.CreateAttempted || !receipt.Preparation.EntryMayExist || receipt.Preparation.LastAcknowledged != storageleveldbwalprepare.StageReserved {
		t.Fatalf("RotateWAL=(%+v,%v), want exact create first error and separate preparation cleanup failure", receipt, rotateErr)
	}
	if file.closes != 1 || device.syncs != 0 || db.state.fileCursor.Next() != 11 || db.state.wal.ActiveLog.Number != 3 {
		t.Fatalf("create error ownership/effects closes=%d syncs=%d cursor=%d active=%d", file.closes, device.syncs, db.state.fileCursor.Next(), db.state.wal.ActiveLog.Number)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func FuzzRecoveredFileCursor(f *testing.F) {
	f.Add(uint64(9), uint64(11))
	f.Add(uint64(0), uint64(0))
	f.Add(uint64(math.MaxUint64), uint64(1))
	f.Add(uint64(1), uint64(math.MaxUint64))
	f.Fuzz(func(t *testing.T, manifestNext, named uint64) {
		name, err := storageleveldbfilename.Format(storageleveldbfilename.File{Kind: storageleveldbfilename.Temp, Number: named})
		if named == 0 {
			name = "000000.dbtmp"
		} else if err != nil {
			t.Fatal(err)
		}
		cursor, gotErr := recoveredFileCursor(manifestNext, []string{"unknown-name", name})
		if manifestNext == math.MaxUint64 || named == math.MaxUint64 {
			if !errors.Is(gotErr, storageleveldbfilenumberreservation.ErrExhausted) {
				t.Fatalf("cursor=%d err=%v, want exhaustion", cursor.Next(), gotErr)
			}
			return
		}
		want := manifestNext + 1
		if named < math.MaxUint64 && named+1 > want {
			want = named + 1
		}
		if gotErr != nil || cursor.Next() != want {
			t.Fatalf("cursor=%d err=%v, want floor %d (manifest=%d named=%d)", cursor.Next(), gotErr, want, manifestNext, named)
		}
	})
}
