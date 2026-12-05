package storageleveldbreadwrite

import (
	"errors"
	"io"

	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"sync"
	"testing"
	"testing/fstest"
	"time"

	storageexactwriteat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbdurabletablewrite "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write"
	storageleveldbheldmanifestwriter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-manifest-writer"
	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbrecoveredpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-recovered-point"
	storageleveldbtablepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbwalretirementexecute "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-execute"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	storagessttableassemble "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-assemble"
)

func flushLimits() FlushLimits {
	return FlushLimits{MaxTableBytes: 1 << 20, MaxEntries: 4096, MaxDataBlockEntries: 128, RestartInterval: 16}
}

func TestLockedFlushPublishesCompleteTableAndKeepsActiveWrites(t *testing.T) {
	requireLinuxLockProfile(t)
	rootPath := t.TempDir()
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatalf("create: %v", err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Put, Key: []byte("keep"), Value: []byte("old")},
		{Kind: storageleveldbwritebatch.Put, Key: []byte("remove"), Value: []byte("old")},
	}); err != nil {
		t.Fatal(err)
	}
	clientAlias := db
	rotated, err := db.RotateWAL()
	if err != nil || !rotated.Installed {
		t.Fatalf("rotate=%+v err=%v", rotated, err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Delete, Key: []byte("remove")},
		{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("before flush")},
	}); err != nil {
		t.Fatal(err)
	}
	firstRetired := db.state.pending.ActiveLog.Name
	firstActive := db.state.wal.ActiveLog.Name
	gotReceipt, err := db.Flush(flushLimits())
	if err != nil {
		t.Fatalf("Flush=(%+v,%v)", gotReceipt, err)
	}
	if !gotReceipt.HasTable || !gotReceipt.MetadataAcknowledged || !gotReceipt.Installed || gotReceipt.Build.EntryCount != 2 || !gotReceipt.Table.Ready {
		t.Fatalf("flush receipt=%+v", gotReceipt)
	}
	if gotReceipt.Retirement.Stage != storageleveldbwalretirementexecute.StageDurable || gotReceipt.RetirementError != nil {
		t.Fatalf("first retirement=%+v err=%v", gotReceipt.Retirement, gotReceipt.RetirementError)
	}
	if _, err := os.Stat(filepath.Join(rootPath, firstRetired)); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("retired first WAL still exists: %v", err)
	}
	if _, err := os.Stat(filepath.Join(rootPath, firstActive)); err != nil {
		t.Fatalf("active WAL was retired: %v", err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("after flush")}}); err != nil {
		t.Fatal(err)
	}
	for key, want := range map[string]string{"keep": "old", "active": "after flush"} {
		got, err := db.Get([]byte(key))
		if err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != want {
			t.Fatalf("Get(%q)=%+v err=%v", key, got, err)
		}
	}
	if got, err := db.Get([]byte("remove")); err != nil || got.Point.Kind != storageleveldbtablepoint.Deleted {
		t.Fatalf("delete=%+v err=%v", got, err)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatalf("second rotate: %v", err)
	}
	secondRetired := db.state.pending.ActiveLog.Name
	if _, err := db.Write([]storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Delete, Key: []byte("keep")},
		{Kind: storageleveldbwritebatch.Put, Key: []byte("newer"), Value: []byte("second flush")},
	}); err != nil {
		t.Fatal(err)
	}
	secondReceipt, err := db.Flush(flushLimits())
	if err != nil || !secondReceipt.HasTable || !secondReceipt.Installed {
		t.Fatalf("second Flush=(%+v,%v)", secondReceipt, err)
	}
	if secondReceipt.Retirement.Stage != storageleveldbwalretirementexecute.StageDurable || secondReceipt.RetirementError != nil {
		t.Fatalf("second retirement=%+v err=%v", secondReceipt.Retirement, secondReceipt.RetirementError)
	}
	if _, err := os.Stat(filepath.Join(rootPath, secondRetired)); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("second retired WAL still exists: %v", err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("after second flush")}}); err != nil {
		t.Fatal(err)
	}
	if got, err := clientAlias.Get([]byte("keep")); err != nil || got.Point.Kind != storageleveldbtablepoint.Deleted {
		t.Fatalf("second-flush deletion=%+v err=%v", got, err)
	}
	if got, err := db.Get([]byte("newer")); err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "second flush" {
		t.Fatalf("second-flush value=%+v err=%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	coldRoot, err := os.OpenRoot(rootPath)
	if err != nil {
		t.Fatal(err)
	}
	cold, _, err := OpenLockedRoot(coldRoot, testLimits())
	if err != nil {
		t.Fatalf("cold open: %v", err)
	}
	for key, want := range map[string]string{"active": "after second flush", "newer": "second flush"} {
		got, err := cold.Get([]byte(key))
		if err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != want {
			t.Fatalf("cold Get(%q)=%+v err=%v", key, got, err)
		}
	}
	for _, key := range []string{"remove", "keep"} {
		if got, err := cold.Get([]byte(key)); err != nil || got.Point.Kind != storageleveldbtablepoint.Deleted {
			t.Fatalf("cold delete %q=%+v err=%v", key, got, err)
		}
	}
	if _, err := os.Stat(filepath.Join(rootPath, gotReceipt.Table.FileName)); err != nil {
		t.Fatalf("published table: %v", err)
	}
	if err := cold.Close(); err != nil {
		t.Fatal(err)
	}
	if err := coldRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestEmptyLockedFlushAdvancesManifestWithoutTable(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if receipt, err := db.Flush(flushLimits()); !errors.Is(err, ErrFlushPending) || !reflect.DeepEqual(receipt, FlushReceipt{}) {
		t.Fatalf("no-pending Flush=(%+v,%v)", receipt, err)
	}
	if db.state.flushWriter != nil {
		t.Fatal("no-pending Flush eagerly opened MANIFEST")
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	receipt, err := db.Flush(flushLimits())
	if err != nil {
		t.Fatalf("empty Flush=(%+v,%v)", receipt, err)
	}
	if receipt.HasTable || receipt.Build.EntryCount != 0 || receipt.Table.CreateAttempted || !receipt.MetadataAcknowledged || !receipt.Installed {
		t.Fatalf("empty receipt=%+v", receipt)
	}
	if db.state.pending != nil || db.state.older.Manifest.Snapshot.Counters.LogNumber != db.state.wal.ActiveLog.Number {
		t.Fatalf("empty flush not installed: pending=%v counters=%+v active=%+v", db.state.pending, db.state.older.Manifest.Snapshot.Counters, db.state.wal.ActiveLog)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestUnlockedAndMissingPendingFlushRefuseWithoutEffects(t *testing.T) {
	var zero DB
	if receipt, err := zero.Flush(flushLimits()); !errors.Is(err, fs.ErrClosed) || !reflect.DeepEqual(receipt, FlushReceipt{}) {
		t.Fatalf("zero Flush=(%+v,%v)", receipt, err)
	}
	path := writeRootFixture(t)
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := OpenRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if receipt, err := db.Flush(flushLimits()); !errors.Is(err, ErrFlushUnavailable) || !reflect.DeepEqual(receipt, FlushReceipt{}) {
		t.Fatalf("unlocked Flush=(%+v,%v)", receipt, err)
	}
	if _, err := db.RotateWAL(); !errors.Is(err, ErrRotationUnavailable) {
		t.Fatalf("unlocked rotate=%v", err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestFlushInvalidAssemblyLimitsHaveNoFileEffects(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("x"), Value: []byte("y")}}); err != nil {
		t.Fatal(err)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	before, err := os.Stat(filepath.Join(path, "MANIFEST-000001"))
	if err != nil {
		t.Fatal(err)
	}
	bad := flushLimits()
	bad.MaxTableBytes = 73
	receipt, err := db.Flush(bad)
	if !errors.Is(err, storagessttableassemble.ErrTableTooLarge) || receipt.Table.CreateAttempted || receipt.MetadataAcknowledged || receipt.Installed {
		t.Fatalf("invalid limits=(%+v,%v)", receipt, err)
	}
	if db.state.flushWriter != nil {
		t.Fatal("invalid assembly limits opened MANIFEST")
	}
	after, err := os.Stat(filepath.Join(path, "MANIFEST-000001"))
	if err != nil || before.Size() != after.Size() {
		t.Fatalf("MANIFEST changed before=%v after=%v err=%v", before.Size(), after, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCloseWaitsForBlockedTableSyncAndFlushKeepsOldView(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("sealed"), Value: []byte("old")}}); err != nil {
		t.Fatal(err)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("before")}}); err != nil {
		t.Fatal(err)
	}
	db.state.mu.Lock()
	configureFlushOwner(db.state, db.state.flushRoot, db.state.manifestLimits)
	db.state.mu.Unlock()
	gate := &blockingTableDirectory{inner: db.state.tableDirectory, entered: make(chan struct{}), release: make(chan struct{})}
	db.state.tableDirectory = gate
	flushDone := make(chan struct {
		receipt FlushReceipt
		err     error
	}, 1)
	go func() {
		r, e := db.Flush(flushLimits())
		flushDone <- struct {
			receipt FlushReceipt
			err     error
		}{r, e}
	}()
	select {
	case <-gate.entered:
	case result := <-flushDone:
		t.Fatalf("Flush returned before table sync: receipt=%+v err=%v", result.receipt, result.err)
	case <-time.After(5 * time.Second):
		t.Fatal("table directory sync did not block")
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("during")}}); err != nil {
		t.Fatalf("active write during table sync: %v", err)
	}
	if got, err := db.Get([]byte("sealed")); err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "old" {
		t.Fatalf("sealed old view=%+v err=%v", got, err)
	}
	if got, err := db.Get([]byte("active")); err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "during" {
		t.Fatalf("active old view=%+v err=%v", got, err)
	}
	closeDone := make(chan error, 1)
	go func() { closeDone <- db.Close() }()
	select {
	case err := <-closeDone:
		close(gate.release)
		<-flushDone
		t.Fatalf("Close returned before blocked sync release: %v", err)
	case <-time.After(25 * time.Millisecond):
	}
	close(gate.release)
	result := <-flushDone
	if !errors.Is(result.err, fs.ErrClosed) || !result.receipt.Table.Ready || result.receipt.MetadataAcknowledged || result.receipt.Installed {
		t.Fatalf("flush after Close=(%+v,%v)", result.receipt, result.err)
	}
	if err := <-closeDone; err != nil {
		t.Fatal(err)
	}
	coldRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	cold, _, err := OpenLockedRoot(coldRoot, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	for key, want := range map[string]string{"sealed": "old", "active": "during"} {
		got, err := cold.Get([]byte(key))
		if err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != want {
			t.Fatalf("cold Get(%q)=%+v err=%v", key, got, err)
		}
	}
	if err := cold.Close(); err != nil {
		t.Fatal(err)
	}
	if err := coldRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

type blockingTableDirectory struct {
	inner   tableDirectoryOwner
	entered chan struct{}
	release chan struct{}
	once    sync.Once
}

func (directory *blockingTableDirectory) CreateExclusive(name string) (storageleveldbdurabletablewrite.File, error) {
	return directory.inner.CreateExclusive(name)
}
func (directory *blockingTableDirectory) Sync() error {
	if err := directory.inner.Sync(); err != nil {
		return err
	}
	directory.once.Do(func() { close(directory.entered); <-directory.release })
	return nil
}
func (directory *blockingTableDirectory) Close() error { return directory.inner.Close() }

func TestFlushTableSyncFailuresKeepOldViewAndConsumeAttemptedName(t *testing.T) {
	requireLinuxLockProfile(t)
	for _, failurePoint := range []string{"file", "directory"} {
		t.Run(failurePoint, func(t *testing.T) {
			path := t.TempDir()
			root, err := os.OpenRoot(path)
			if err != nil {
				t.Fatal(err)
			}
			db, _, err := CreateLockedRoot(root, testLimits())
			if err != nil {
				t.Fatal(err)
			}
			if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("retry"), Value: []byte("old view")}}); err != nil {
				t.Fatal(err)
			}
			if _, err := db.RotateWAL(); err != nil {
				t.Fatal(err)
			}
			db.state.mu.Lock()
			configureFlushOwner(db.state, db.state.flushRoot, db.state.manifestLimits)
			db.state.mu.Unlock()
			sentinel := errors.New("injected table sync acknowledgement loss")
			db.state.mu.Lock()
			inner := db.state.tableDirectory
			failing := &injectedTableDirectory{inner: inner, sentinel: sentinel, failFile: failurePoint == "file", failDir: failurePoint == "directory"}
			db.state.tableDirectory = failing
			db.state.mu.Unlock()
			first, firstErr := db.Flush(flushLimits())
			if firstErr != sentinel || !first.Table.CreateAttempted || first.Table.Ready || first.MetadataAcknowledged || first.Installed {
				t.Fatalf("first Flush=(%+v,%v)", first, firstErr)
			}
			if db.state.fileCursor.Next() != first.Table.NextCursor.Next() {
				t.Fatalf("attempted cursor=%d receipt next=%d", db.state.fileCursor.Next(), first.Table.NextCursor.Next())
			}
			if got, err := db.Get([]byte("retry")); err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "old view" {
				t.Fatalf("old view after failed table sync=%+v err=%v", got, err)
			}
			db.state.mu.Lock()
			db.state.tableDirectory = inner
			db.state.mu.Unlock()
			second, secondErr := db.Flush(flushLimits())
			if secondErr != nil || !second.Installed || second.Table.FileNumber <= first.Table.FileNumber {
				t.Fatalf("retry Flush=(%+v,%v), first=%+v", second, secondErr, first)
			}
			if got, err := db.Get([]byte("retry")); err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "old view" {
				t.Fatalf("view after retry=%+v err=%v", got, err)
			}
			if err := db.Close(); err != nil {
				t.Fatal(err)
			}
			if err := root.Close(); err != nil {
				t.Fatal(err)
			}
		})
	}
}

type injectedTableDirectory struct {
	inner    tableDirectoryOwner
	sentinel error
	failFile bool
	failDir  bool
}

func (directory *injectedTableDirectory) CreateExclusive(name string) (storageleveldbdurabletablewrite.File, error) {
	file, err := directory.inner.CreateExclusive(name)
	if err != nil {
		return file, err
	}
	if directory.failFile {
		return &injectedTableFile{File: file, sentinel: directory.sentinel}, nil
	}
	return file, nil
}
func (directory *injectedTableDirectory) Sync() error {
	if err := directory.inner.Sync(); err != nil {
		return err
	}
	if directory.failDir {
		directory.failDir = false
		return directory.sentinel
	}
	return nil
}
func (directory *injectedTableDirectory) Close() error { return directory.inner.Close() }

type injectedTableFile struct {
	storageleveldbdurabletablewrite.File
	sentinel error
}

func (file *injectedTableFile) Sync() error {
	if err := file.File.Sync(); err != nil {
		return err
	}
	return file.sentinel
}

func TestFlushLostManifestSyncAckKeepsOldViewAndColdRecovery(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("ambiguous"), Value: []byte("durable table")}}); err != nil {
		t.Fatal(err)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	db.state.mu.Lock()
	configureFlushOwner(db.state, db.state.flushRoot, db.state.manifestLimits)
	retiredWAL := db.state.pending.ActiveLog.Name
	oldEnd := db.state.flushWriter.End()
	device := &lostManifestSync{File: db.state.manifestFile, sentinel: errors.New("manifest sync acknowledgement lost")}
	writer, err := storageleveldbheldmanifestwriter.Open(device, oldEnd, storageleveldbheldmanifestwriter.Limits{
		MaxRecordBytes: db.state.manifestLimits.MaxRecordBytes, MaxEntries: db.state.manifestLimits.MaxEntries, MaxFieldBytes: db.state.manifestLimits.MaxFieldBytes,
	})
	if err != nil {
		db.state.mu.Unlock()
		t.Fatal(err)
	}
	db.state.flushWriter = writer
	db.state.mu.Unlock()
	receipt, err := db.Flush(flushLimits())
	if err != device.sentinel || receipt.MetadataAcknowledged || receipt.Installed || !receipt.Manifest.Poisoned || receipt.Manifest.Progress.Stage != storageleveldblogdurableappend.StageSyncUncertain || !receipt.Table.Ready {
		t.Fatalf("lost MANIFEST sync=(%+v,%v)", receipt, err)
	}
	if receipt.Retirement.Stage != storageleveldbwalretirementexecute.StageNoEffects || receipt.RetirementError != nil {
		t.Fatalf("uncertain MANIFEST attempted retirement: %+v err=%v", receipt.Retirement, receipt.RetirementError)
	}
	if _, retryErr := db.Flush(flushLimits()); !errors.Is(retryErr, ErrFlushPoisoned) {
		t.Fatalf("retry after uncertain metadata=%v", retryErr)
	}
	if got, err := db.Get([]byte("ambiguous")); err != nil || got.Source != storageleveldbrecoveredpoint.SourceWAL || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "durable table" {
		t.Fatalf("live old view=%+v err=%v", got, err)
	}
	if _, err := os.Stat(filepath.Join(path, retiredWAL)); err != nil {
		t.Fatalf("retired WAL name removed before separate retirement work: %v", err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	coldRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	cold, _, err := OpenLockedRoot(coldRoot, testLimits())
	if err != nil {
		t.Fatalf("cold open: %v", err)
	}
	if got, err := cold.Get([]byte("ambiguous")); err != nil || got.Source != storageleveldbrecoveredpoint.SourceTable || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "durable table" {
		t.Fatalf("cold view=%+v err=%v", got, err)
	}
	if err := cold.Close(); err != nil {
		t.Fatal(err)
	}
	if err := coldRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

type lostManifestSync struct {
	*os.File
	sentinel error
}

func (device *lostManifestSync) Sync() error {
	if err := device.File.Sync(); err != nil {
		return err
	}
	return device.sentinel
}

func TestFlushSealsOlderRecoveredWALAndPendingWALTogether(t *testing.T) {
	requireLinuxLockProfile(t)
	files := fixture(t)
	edit := storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("leveldb.BytewiseComparator")},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
		PrevLogNumber:  storageleveldbversionedit.OptionalNumber{Present: true, Value: 2},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 0},
	}
	manifest, err := storageleveldbversionedit.Encode(edit, 4096, 1024)
	if err != nil {
		t.Fatal(err)
	}
	manifestFrame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, manifest)
	if err != nil {
		t.Fatal(err)
	}
	files["MANIFEST-7"] = &fstest.MapFile{Data: manifestFrame}
	oldBatch, err := storageleveldbwritebatch.Encode(storageleveldbwritebatch.Batch{Sequence: 1, Operations: []storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Put, Key: []byte("older-only"), Value: []byte("from older WAL")},
		{Kind: storageleveldbwritebatch.Put, Key: []byte("removed"), Value: []byte("stale value")},
	}}, 64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	oldFrame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, oldBatch)
	if err != nil {
		t.Fatal(err)
	}
	newBatch, err := storageleveldbwritebatch.Encode(storageleveldbwritebatch.Batch{Sequence: 3, Operations: []storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Delete, Key: []byte("removed")},
		{Kind: storageleveldbwritebatch.Put, Key: []byte("current"), Value: []byte("from pending WAL")},
	}}, 64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	newFrame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, newBatch)
	if err != nil {
		t.Fatal(err)
	}
	files["000002.log"] = &fstest.MapFile{Data: oldFrame}
	files["000003.log"] = &fstest.MapFile{Data: newFrame}
	path := t.TempDir()
	for name, file := range files {
		if err := os.WriteFile(filepath.Join(path, name), file.Data, 0600); err != nil {
			t.Fatal(err)
		}
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := OpenLockedRoot(root, testLimits())
	if err != nil {
		t.Fatalf("open multi-WAL: %v", err)
	}
	if len(db.state.older.WAL.Runs) != 1 || db.state.older.WAL.Runs[0].Log.Number != 2 {
		t.Fatalf("older WAL state=%+v", db.state.older.WAL)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	receipt, err := db.Flush(flushLimits())
	if err != nil || !receipt.Installed || receipt.Build.EntryCount != 4 {
		t.Fatalf("multi-WAL Flush=(%+v,%v)", receipt, err)
	}
	for key, want := range map[string]string{"older-only": "from older WAL", "current": "from pending WAL"} {
		got, err := db.Get([]byte(key))
		if err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != want {
			t.Fatalf("Get(%q)=%+v err=%v", key, got, err)
		}
	}
	if got, err := db.Get([]byte("removed")); err != nil || got.Point.Kind != storageleveldbtablepoint.Deleted {
		t.Fatalf("merged tombstone=%+v err=%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	coldRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	cold, _, err := OpenLockedRoot(coldRoot, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if got, err := cold.Get([]byte("older-only")); err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "from older WAL" {
		t.Fatalf("cold older-only=%+v err=%v", got, err)
	}
	if got, err := cold.Get([]byte("removed")); err != nil || got.Point.Kind != storageleveldbtablepoint.Deleted {
		t.Fatalf("cold tombstone=%+v err=%v", got, err)
	}
	if err := cold.Close(); err != nil {
		t.Fatal(err)
	}
	if err := coldRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestFlushShortManifestWriteKeepsPriorWALViewAndOrphanTable(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("short-write"), Value: []byte("still in WAL")}}); err != nil {
		t.Fatal(err)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	db.state.mu.Lock()
	configureFlushOwner(db.state, db.state.flushRoot, db.state.manifestLimits)
	pendingName := db.state.pending.ActiveLog.Name
	device := &shortManifestWrite{File: db.state.manifestFile}
	writer, err := storageleveldbheldmanifestwriter.Open(device, db.state.flushWriter.End(), storageleveldbheldmanifestwriter.Limits{
		MaxRecordBytes: db.state.manifestLimits.MaxRecordBytes, MaxEntries: db.state.manifestLimits.MaxEntries, MaxFieldBytes: db.state.manifestLimits.MaxFieldBytes,
	})
	if err != nil {
		db.state.mu.Unlock()
		t.Fatal(err)
	}
	db.state.flushWriter = writer
	db.state.mu.Unlock()
	receipt, err := db.Flush(flushLimits())
	if err != storageexactwriteat.ErrShortWrite || !receipt.Table.Ready || receipt.MetadataAcknowledged || receipt.Installed || !receipt.Manifest.Poisoned || receipt.Manifest.Progress.Stage != storageleveldblogdurableappend.StageWriteAttempted || receipt.Manifest.AcknowledgedEnd != receipt.Manifest.PriorEnd {
		t.Fatalf("short MANIFEST write=(%+v,%v)", receipt, err)
	}
	if receipt.Retirement.Stage != storageleveldbwalretirementexecute.StageNoEffects || receipt.RetirementError != nil {
		t.Fatalf("partial MANIFEST attempted retirement: %+v err=%v", receipt.Retirement, receipt.RetirementError)
	}
	if _, retryErr := db.Flush(flushLimits()); !errors.Is(retryErr, ErrFlushPoisoned) {
		t.Fatalf("retry after short write=%v", retryErr)
	}
	if _, err := os.Stat(filepath.Join(path, receipt.Table.FileName)); err != nil {
		t.Fatalf("expected completed SST orphan: %v", err)
	}
	if _, err := os.Stat(filepath.Join(path, pendingName)); err != nil {
		t.Fatalf("pending WAL removed: %v", err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	coldRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	cold, _, err := OpenLockedRoot(coldRoot, testLimits())
	if err != nil {
		t.Fatalf("cold open previous WAL view: %v", err)
	}
	got, err := cold.Get([]byte("short-write"))
	if err != nil || got.Source != storageleveldbrecoveredpoint.SourceWAL || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "still in WAL" {
		t.Fatalf("cold previous view=%+v err=%v", got, err)
	}
	if err := cold.Close(); err != nil {
		t.Fatal(err)
	}
	if err := coldRoot.Close(); err != nil {
		t.Fatal(err)
	}
}

type shortManifestWrite struct {
	*os.File
	written bool
}

func (device *shortManifestWrite) WriteAt(payload []byte, offset int64) (int, error) {
	if !device.written && len(payload) > 1 {
		device.written = true
		count := len(payload) / 2
		return device.File.WriteAt(payload[:count], offset)
	}
	return device.File.WriteAt(payload, offset)
}

type scriptedRetirementDirectory struct {
	rotationDirectory
	removeName       string
	removeErr        error
	removeAfterError bool
	syncErr          error
	entered          chan struct{}
	release          chan struct{}
	once             sync.Once
	mu               sync.Mutex
	removeCalls      int
	syncCalls        int
}

func (directory *scriptedRetirementDirectory) RemoveWAL(name string) error {
	directory.mu.Lock()
	directory.removeCalls++
	directory.mu.Unlock()
	if directory.entered != nil && name == directory.removeName {
		directory.once.Do(func() { close(directory.entered) })
		<-directory.release
	}
	if name == directory.removeName && directory.removeErr != nil {
		if directory.removeAfterError {
			if err := directory.rotationDirectory.RemoveWAL(name); err != nil {
				return err
			}
		}
		return directory.removeErr
	}
	return directory.rotationDirectory.RemoveWAL(name)
}

func (directory *scriptedRetirementDirectory) Sync() error {
	directory.mu.Lock()
	directory.syncCalls++
	directory.mu.Unlock()
	if err := directory.rotationDirectory.Sync(); err != nil {
		return err
	}
	return directory.syncErr
}

type closeErrorCloser struct {
	io.Closer
	err error
}

func (closer closeErrorCloser) Close() error {
	_ = closer.Closer.Close()
	return closer.err
}

func TestFlushPendingCloseErrorPreservesPublicationAndSkipsRetirement(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("close"), Value: []byte("published")}}); err != nil {
		t.Fatal(err)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	name := db.state.pending.ActiveLog.Name
	sentinel := errors.New("sealed WAL close failed")
	db.state.pending.closer = closeErrorCloser{Closer: db.state.pending.closer, err: sentinel}
	receipt, err := db.Flush(flushLimits())
	if err != sentinel || receipt.CleanupError != sentinel || !receipt.MetadataAcknowledged || !receipt.Installed || receipt.Retirement.Stage != storageleveldbwalretirementexecute.StageNoEffects || receipt.RetirementError != nil {
		t.Fatalf("Flush=(%+v,%v)", receipt, err)
	}
	if _, err := os.Stat(filepath.Join(path, name)); err != nil {
		t.Fatalf("WAL retired after close refusal: %v", err)
	}
	if got, err := db.Get([]byte("close")); err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "published" {
		t.Fatalf("Get=%+v err=%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

type retirementTicketFixture struct {
	db      DB
	root    *os.Root
	path    string
	dir     *scriptedRetirementDirectory
	ticket  WALRetirementTicket
	walName string
}

func newRetirementTicketFixture(t *testing.T) retirementTicketFixture {
	t.Helper()
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("ticket-value"), Value: []byte("committed")}}); err != nil {
		t.Fatal(err)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	walName := db.state.pending.ActiveLog.Name
	fault := &scriptedRetirementDirectory{rotationDirectory: db.state.rotationDir, removeName: walName, removeErr: errors.New("first unlink acknowledgement lost")}
	db.state.rotationDir = fault
	receipt, err := db.Flush(flushLimits())
	if err != nil || receipt.Retirement.Stage != storageleveldbwalretirementexecute.StageRemovalsIncomplete || receipt.RetirementError != fault.removeErr || receipt.RetirementTicket.ticket == nil {
		_ = db.Close()
		t.Fatalf("initial Flush=(%+v,%v)", receipt, err)
	}
	return retirementTicketFixture{db: db, root: nil, path: path, dir: fault, ticket: receipt.RetirementTicket, walName: walName}
}

func TestRetirementTicketIsOwnerBoundRetryableAndCopySafe(t *testing.T) {
	fixture := newRetirementTicketFixture(t)
	defer fixture.db.Close()
	alias := fixture.ticket
	if _, err := os.Stat(filepath.Join(fixture.path, fixture.walName)); err != nil {
		t.Fatalf("first failure unexpectedly removed WAL: %v", err)
	}
	foreignPath := t.TempDir()
	foreignRoot, err := os.OpenRoot(foreignPath)
	if err != nil {
		t.Fatal(err)
	}
	foreign, _, err := CreateLockedRoot(foreignRoot, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	beforeRemoves, beforeSyncs := fixture.dir.callCounts()
	if _, err := foreign.RetryRetirement(fixture.ticket); err != ErrForeignRetirementTicket {
		t.Fatalf("foreign retry=%v", err)
	}
	afterRemoves, afterSyncs := fixture.dir.callCounts()
	if beforeRemoves != afterRemoves || beforeSyncs != afterSyncs {
		t.Fatal("foreign ticket invoked effects")
	}
	if err := foreign.Close(); err != nil {
		t.Fatal(err)
	}
	if err := foreignRoot.Close(); err != nil {
		t.Fatal(err)
	}

	secondFailure := errors.New("second unlink acknowledgement lost")
	fixture.dir.removeErr = secondFailure
	if got, err := fixture.db.RetryRetirement(fixture.ticket); err != secondFailure || got.Stage != storageleveldbwalretirementexecute.StageRemovalsIncomplete {
		t.Fatalf("second retry=(%+v,%v)", got, err)
	}
	fixture.dir.removeErr = nil
	got, err := fixture.db.RetryRetirement(fixture.ticket)
	if err != nil || got.Stage != storageleveldbwalretirementexecute.StageDurable || len(got.Attempts) != 1 || got.Attempts[0].Disposition != storageleveldbwalretirementexecute.DispositionRemoved {
		t.Fatalf("successful retry=(%+v,%v)", got, err)
	}
	if _, err := os.Stat(filepath.Join(fixture.path, fixture.walName)); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("WAL remains after retry: %v", err)
	}
	beforeRemoves, beforeSyncs = fixture.dir.callCounts()
	if _, err := fixture.db.RetryRetirement(alias); err != ErrConsumedRetirementTicket {
		t.Fatalf("completed alias retry=%v", err)
	}
	afterRemoves, afterSyncs = fixture.dir.callCounts()
	if beforeRemoves != afterRemoves || beforeSyncs != afterSyncs {
		t.Fatal("consumed alias invoked effects")
	}
}

func TestRetirementTicketReplaysLostUnlinkAndSyncAcknowledgements(t *testing.T) {
	t.Run("unlink effect", func(t *testing.T) {
		fixture := newRetirementTicketFixture(t)
		defer fixture.db.Close()
		fixture.dir.removeAfterError = true
		lost := errors.New("unlink acknowledgement lost after removal")
		fixture.dir.removeErr = lost
		if _, err := fixture.db.RetryRetirement(fixture.ticket); err != lost {
			t.Fatalf("retry error=%v", err)
		}
		if _, err := os.Stat(filepath.Join(fixture.path, fixture.walName)); !errors.Is(err, fs.ErrNotExist) {
			t.Fatalf("unlink effect absent: %v", err)
		}
		fixture.dir.removeErr, fixture.dir.removeAfterError = nil, false
		got, err := fixture.db.RetryRetirement(fixture.ticket)
		if err != nil || got.Stage != storageleveldbwalretirementexecute.StageDurable || got.Attempts[0].Disposition != storageleveldbwalretirementexecute.DispositionAbsent {
			t.Fatalf("retry=(%+v,%v)", got, err)
		}
	})
	t.Run("directory sync effect", func(t *testing.T) {
		fixture := newRetirementTicketFixture(t)
		defer fixture.db.Close()
		lost := errors.New("directory sync acknowledgement lost")
		fixture.dir.removeErr = nil
		fixture.dir.syncErr = lost
		got, err := fixture.db.RetryRetirement(fixture.ticket)
		if err != lost || got.Stage != storageleveldbwalretirementexecute.StageDirectorySyncUncertain {
			t.Fatalf("retry=(%+v,%v)", got, err)
		}
		fixture.dir.syncErr = nil
		got, err = fixture.db.RetryRetirement(fixture.ticket)
		if err != nil || got.Stage != storageleveldbwalretirementexecute.StageDurable || got.Attempts[0].Disposition != storageleveldbwalretirementexecute.DispositionAbsent {
			t.Fatalf("second retry=(%+v,%v)", got, err)
		}
	})
}

func TestRetirementTicketRevalidatesManifestAndWriterSlots(t *testing.T) {
	fixture := newRetirementTicketFixture(t)
	defer fixture.db.Close()
	prior := fixture.db.state.older.Manifest.Snapshot.Counters
	old := fixture.db.state.older.Manifest.Snapshot.Counters
	old.PrevLogNumber = fixture.ticket.ticket.remove[0].Number
	fixture.db.state.older.Manifest.Snapshot.Counters = old
	beforeRemoves, beforeSyncs := fixture.dir.callCounts()
	if _, err := fixture.db.RetryRetirement(fixture.ticket); err != ErrStaleRetirementTicket {
		t.Fatalf("stale ticket=%v", err)
	}
	afterRemoves, afterSyncs := fixture.dir.callCounts()
	if beforeRemoves != afterRemoves || beforeSyncs != afterSyncs {
		t.Fatal("stale ticket invoked effects")
	}
	fixture.db.state.older.Manifest.Snapshot.Counters = prior
	fixture.db.state.wal.ActiveLog.Number = fixture.ticket.ticket.remove[0].Number
	if _, err := fixture.db.RetryRetirement(fixture.ticket); err != ErrStaleRetirementTicket {
		t.Fatalf("live-writer ticket=%v", err)
	}
	afterLiveRemoves, afterLiveSyncs := fixture.dir.callCounts()
	if beforeRemoves != afterLiveRemoves || beforeSyncs != afterLiveSyncs {
		t.Fatal("live-writer ticket invoked effects")
	}
}

func TestRetirementRetryAllowsFreshRotationAndKeepsCloseLease(t *testing.T) {
	fixture := newRetirementTicketFixture(t)
	defer fixture.db.Close()
	entered, release := make(chan struct{}), make(chan struct{})
	fixture.dir.removeErr = nil
	fixture.dir.entered, fixture.dir.release = entered, release
	retried := make(chan struct {
		receipt storageleveldbwalretirementexecute.Receipt
		err     error
	}, 1)
	go func() {
		receipt, err := fixture.db.RetryRetirement(fixture.ticket)
		retried <- struct {
			receipt storageleveldbwalretirementexecute.Receipt
			err     error
		}{receipt, err}
	}()
	select {
	case <-entered:
	case <-time.After(5 * time.Second):
		t.Fatal("retry did not reach held removal")
	}
	if got, err := fixture.db.Get([]byte("ticket-value")); err != nil || got.Source != storageleveldbrecoveredpoint.SourceTable {
		t.Fatalf("Get during retry=%+v err=%v", got, err)
	}
	if _, err := fixture.db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("retry-concurrent"), Value: []byte("ok")}}); err != nil {
		t.Fatalf("Write during retry: %v", err)
	}
	rotated, err := fixture.db.RotateWAL()
	if err != nil || !rotated.Installed {
		t.Fatalf("RotateWAL during retry=(%+v,%v)", rotated, err)
	}
	newPending, newActive := fixture.db.state.pending.ActiveLog.Name, fixture.db.state.wal.ActiveLog.Name
	if _, err := fixture.db.Flush(flushLimits()); err != ErrFlushInProgress {
		t.Fatalf("Flush during retry=%v", err)
	}
	otherRoot, err := os.OpenRoot(fixture.path)
	if err != nil {
		t.Fatal(err)
	}
	lease, err := storageleveldbdirectorylock.Acquire(otherRoot)
	if err == nil {
		_ = lease.Close()
		t.Fatal("directory lease released during retry")
	}
	if !errors.Is(err, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("competing owner error=%v", err)
	}
	if err := otherRoot.Close(); err != nil {
		t.Fatal(err)
	}
	closed := make(chan error, 1)
	go func() { closed <- fixture.db.Close() }()
	select {
	case err := <-closed:
		t.Fatalf("Close passed retry callback: %v", err)
	case <-time.After(40 * time.Millisecond):
	}
	close(release)
	select {
	case result := <-retried:
		if result.err != nil || result.receipt.Stage != storageleveldbwalretirementexecute.StageDurable {
			t.Fatalf("retry=(%+v,%v)", result.receipt, result.err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("retry did not finish")
	}
	select {
	case err := <-closed:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("Close did not finish")
	}
	for _, name := range []string{newPending, newActive} {
		if _, err := os.Stat(filepath.Join(fixture.path, name)); err != nil {
			t.Fatalf("fresh successor %s missing: %v", name, err)
		}
	}
}

func (directory *scriptedRetirementDirectory) callCounts() (int, int) {
	directory.mu.Lock()
	defer directory.mu.Unlock()
	return directory.removeCalls, directory.syncCalls
}

func TestFlushRetirementErrorsDoNotPoisonInstalledData(t *testing.T) {
	for _, mode := range []string{"remove", "sync"} {
		t.Run(mode, func(t *testing.T) {
			requireLinuxLockProfile(t)
			path := t.TempDir()
			root, err := os.OpenRoot(path)
			if err != nil {
				t.Fatal(err)
			}
			db, _, err := CreateLockedRoot(root, testLimits())
			if err != nil {
				t.Fatal(err)
			}
			if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("retire-failure"), Value: []byte("committed")}}); err != nil {
				t.Fatal(err)
			}
			if _, err := db.RotateWAL(); err != nil {
				t.Fatal(err)
			}
			oldName := db.state.pending.ActiveLog.Name
			sentinel := errors.New("retirement " + mode + " failed")
			fault := &scriptedRetirementDirectory{rotationDirectory: db.state.rotationDir, removeName: oldName}
			if mode == "remove" {
				fault.removeErr = sentinel
			} else {
				fault.syncErr = sentinel
			}
			db.state.rotationDir = fault
			receipt, err := db.Flush(flushLimits())
			if err != nil || receipt.RetirementError != sentinel || receipt.Retirement.Stage == storageleveldbwalretirementexecute.StageDurable || !receipt.Installed || !receipt.MetadataAcknowledged {
				t.Fatalf("Flush=(%+v,%v)", receipt, err)
			}
			if mode == "remove" && (receipt.Retirement.Stage != storageleveldbwalretirementexecute.StageRemovalsIncomplete || len(receipt.Retirement.Attempts) != 1 || receipt.Retirement.Attempts[0].Disposition != storageleveldbwalretirementexecute.DispositionUncertain) {
				t.Fatalf("remove receipt=%+v", receipt.Retirement)
			}
			if mode == "sync" && receipt.Retirement.Stage != storageleveldbwalretirementexecute.StageDirectorySyncUncertain {
				t.Fatalf("sync receipt=%+v", receipt.Retirement)
			}
			if db.state.flushPoison != nil {
				t.Fatalf("retirement poisoned MANIFEST owner: %v", db.state.flushPoison)
			}
			got, err := db.Get([]byte("retire-failure"))
			if err != nil || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "committed" {
				t.Fatalf("Get=%+v err=%v", got, err)
			}
			if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("still-writable"), Value: []byte(mode)}}); err != nil {
				t.Fatalf("Write after retirement error: %v", err)
			}
			if mode == "remove" {
				if _, err := os.Stat(filepath.Join(path, oldName)); err != nil {
					t.Fatalf("remove refusal changed WAL: %v", err)
				}
			} else if _, err := os.Stat(filepath.Join(path, oldName)); !errors.Is(err, fs.ErrNotExist) {
				t.Fatalf("lost directory sync should retain removal effect: %v", err)
			}
			if err := db.Close(); err != nil {
				t.Fatal(err)
			}
			if err := root.Close(); err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestFlushRetirementKeepsLeaseAndAllowsRotationDuringCallback(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("sealed"), Value: []byte("table")}}); err != nil {
		t.Fatal(err)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	retiredName := db.state.pending.ActiveLog.Name
	entered, release := make(chan struct{}), make(chan struct{})
	db.state.rotationDir = &scriptedRetirementDirectory{rotationDirectory: db.state.rotationDir, removeName: retiredName, entered: entered, release: release}
	type flushResult struct {
		receipt FlushReceipt
		err     error
	}
	flushed := make(chan flushResult, 1)
	go func() { receipt, err := db.Flush(flushLimits()); flushed <- flushResult{receipt, err} }()
	select {
	case <-entered:
	case <-time.After(5 * time.Second):
		t.Fatal("retirement callback did not block")
	}
	if got, err := db.Get([]byte("sealed")); err != nil || got.Source != storageleveldbrecoveredpoint.SourceTable {
		t.Fatalf("Get during retirement=%+v err=%v", got, err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("while-retiring"), Value: []byte("active")}}); err != nil {
		t.Fatalf("Write during retirement: %v", err)
	}
	if rotated, err := db.RotateWAL(); err != nil || !rotated.Installed {
		t.Fatalf("RotateWAL during retirement=(%+v,%v)", rotated, err)
	}
	newPending, newActive := db.state.pending.ActiveLog.Name, db.state.wal.ActiveLog.Name
	secondRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	lease, lockErr := storageleveldbdirectorylock.Acquire(secondRoot)
	if lockErr == nil {
		_ = lease.Close()
		t.Fatal("second owner acquired lease during retirement")
	}
	if !errors.Is(lockErr, storageleveldbdirectorylock.ErrBusy) {
		t.Fatalf("second lease error=%v", lockErr)
	}
	if err := secondRoot.Close(); err != nil {
		t.Fatal(err)
	}
	closeDone := make(chan error, 1)
	go func() { closeDone <- db.Close() }()
	select {
	case err := <-closeDone:
		t.Fatalf("Close passed active retirement: %v", err)
	case <-time.After(40 * time.Millisecond):
	}
	close(release)
	select {
	case result := <-flushed:
		if result.err != nil || result.receipt.Retirement.Stage != storageleveldbwalretirementexecute.StageDurable {
			t.Fatalf("Flush=(%+v,%v)", result.receipt, result.err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("flush did not finish")
	}
	select {
	case err := <-closeDone:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("Close did not finish")
	}
	if _, err := os.Stat(filepath.Join(path, retiredName)); !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("retired WAL remains: %v", err)
	}
	for _, name := range []string{newPending, newActive} {
		if _, err := os.Stat(filepath.Join(path, name)); err != nil {
			t.Fatalf("raced successor %s missing: %v", name, err)
		}
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}

func FuzzFlushReceiptBoundaries(f *testing.F) {
	f.Add(uint16(73), uint8(1), uint8(1), uint8(1))
	f.Add(uint16(256), uint8(8), uint8(4), uint8(2))
	f.Add(uint16(0), uint8(0), uint8(0), uint8(0))
	f.Fuzz(func(t *testing.T, maxBytes uint16, maxEntries, dataEntries, restart uint8) {
		requireLinuxLockProfile(t)
		path := t.TempDir()
		root, err := os.OpenRoot(path)
		if err != nil {
			t.Fatal(err)
		}
		db, _, err := CreateLockedRoot(root, testLimits())
		if err != nil {
			t.Fatal(err)
		}
		if err := root.Close(); err != nil {
			t.Fatal(err)
		}
		if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("fuzz-key"), Value: []byte("bounded-value")}}); err != nil {
			t.Fatal(err)
		}
		if _, err := db.RotateWAL(); err != nil {
			t.Fatal(err)
		}
		limits := FlushLimits{MaxTableBytes: uint64(maxBytes), MaxEntries: uint64(maxEntries), MaxDataBlockEntries: int(dataEntries), RestartInterval: int(restart)}
		receipt, flushErr := db.Flush(limits)
		if flushErr != nil {
			if receipt.Table.CreateAttempted || receipt.Manifest.Progress.Stage != storageleveldblogdurableappend.StageNoEffects || receipt.MetadataAcknowledged || receipt.Installed {
				t.Fatalf("preflight refusal reported later effects: receipt=%+v err=%v", receipt, flushErr)
			}
			if db.state.pending == nil {
				t.Fatal("preflight refusal consumed pending WAL")
			}
		} else if !receipt.HasTable || !receipt.Table.Ready || !receipt.MetadataAcknowledged || !receipt.Installed {
			t.Fatalf("successful receipt lacks durable boundaries: %+v", receipt)
		}
		if err := db.Close(); err != nil {
			t.Fatal(err)
		}
	})
}

func TestFlushRetriesLazyManifestAdmissionAfterNoEffectRefusal(t *testing.T) {
	requireLinuxLockProfile(t)
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	db, _, err := CreateLockedRoot(root, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("retry-setup"), Value: []byte("present")}}); err != nil {
		t.Fatal(err)
	}
	if _, err := db.RotateWAL(); err != nil {
		t.Fatal(err)
	}
	currentPath := filepath.Join(path, "CURRENT")
	originalCurrent, err := os.ReadFile(currentPath)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(currentPath, []byte("broken-current\n"), 0600); err != nil {
		t.Fatal(err)
	}
	first, firstErr := db.Flush(flushLimits())
	if firstErr == nil || first.Table.CreateAttempted || first.Manifest.Progress.Stage != storageleveldblogdurableappend.StageNoEffects || db.state.pending == nil || db.state.flushWriter != nil || db.state.flushRoot == nil {
		t.Fatalf("no-effect setup refusal=(%+v,%v), state=%+v", first, firstErr, db.state)
	}
	if err := os.WriteFile(currentPath, originalCurrent, 0600); err != nil {
		t.Fatal(err)
	}
	second, secondErr := db.Flush(flushLimits())
	if secondErr != nil || !second.Installed || !second.Table.Ready {
		t.Fatalf("lazy setup retry=(%+v,%v)", second, secondErr)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}
