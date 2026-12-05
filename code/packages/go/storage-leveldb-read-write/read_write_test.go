package storageleveldbreadwrite

import (
	"encoding/binary"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"testing/fstest"
	"time"

	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbtablepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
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
	syncGate    chan struct{}
	syncEntered chan struct{}
	syncErr     error
}

func (f *memoryFile) Read([]byte) (int, error)   { return 0, io.EOF }
func (f *memoryFile) Stat() (fs.FileInfo, error) { return memInfo{size: int64(len(f.data))}, nil }
func (f *memoryFile) Close() error               { f.mu.Lock(); f.closed++; f.mu.Unlock(); return nil }
func (f *memoryFile) ReadAt(p []byte, off int64) (int, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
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
	f.data = f.data[:n]
	return nil
}
func (f *memoryFile) Sync() error {
	f.mu.Lock()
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
	return d.MapFS.Open(name)
}

type tableInfo struct{}

func (tableInfo) Name() string       { return "000004.ldb" }
func (tableInfo) Size() int64        { return 74 }
func (tableInfo) Mode() fs.FileMode  { return 0600 }
func (tableInfo) ModTime() time.Time { return time.Time{} }
func (tableInfo) IsDir() bool        { return false }
func (tableInfo) Sys() any           { return nil }

type trackedTableFile struct{ memoryFile }

func (f *trackedTableFile) Stat() (fs.FileInfo, error) { return tableInfo{}, nil }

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
func testLimits() storageleveldbdirectoryrecovery.Limits {
	return storageleveldbdirectoryrecovery.Limits{Manifest: storageleveldbheldversionrecovery.Limits{MaxRecordBytes: 4096, MaxEntries: 64, MaxFieldBytes: 1024}, WAL: storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 4096, MaxOperations: 64, MaxFieldBytes: 1024}}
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
