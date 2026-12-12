package storageleveldbreadonly

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io/fs"
	"reflect"
	"sync"
	"testing"
	"testing/fstest"

	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbrecoveredpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-recovered-point"
	storageleveldbpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
)

func testLimits() storageleveldbdirectoryrecovery.Limits {
	return storageleveldbdirectoryrecovery.Limits{
		Manifest: storageleveldbheldversionrecovery.Limits{MaxRecordBytes: 4096, MaxEntries: 64, MaxFieldBytes: 1024},
		WAL:      storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 4096, MaxOperations: 64, MaxFieldBytes: 1024},
	}
}

func testDirectory(t *testing.T, withPut bool) fstest.MapFS {
	t.Helper()
	edit, err := storageleveldbversionedit.Encode(storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte(bytewiseComparator)},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 5},
	}, 4096, 1024)
	if err != nil {
		t.Fatal(err)
	}
	manifest, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, edit)
	if err != nil {
		t.Fatal(err)
	}
	wal := []byte(nil)
	if withPut {
		batch := make([]byte, 16)
		binary.LittleEndian.PutUint64(batch[:8], 12)
		binary.LittleEndian.PutUint32(batch[8:12], 1)
		batch[12] = 1 // Put
		batch[13] = 1 // key length
		batch[14] = 'k'
		batch[15] = 0 // an explicitly empty value
		wal, err = storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, batch)
		if err != nil {
			t.Fatal(err)
		}
	}
	return fstest.MapFS{
		"CURRENT":    &fstest.MapFile{Data: []byte("MANIFEST-7\n")},
		"MANIFEST-7": &fstest.MapFile{Data: manifest},
		"000003.log": &fstest.MapFile{Data: wal},
	}
}

func TestOpenGetAndLastSequenceRetainRecoveredWALAfterDirectoryWithdrawal(t *testing.T) {
	directory := testDirectory(t, true)
	db, err := Open(directory, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if got := db.LastSequence(); got != 12 {
		t.Fatalf("LastSequence=%d, want 12", got)
	}
	delete(directory, "CURRENT")
	delete(directory, "MANIFEST-7")
	delete(directory, "000003.log")
	got, err := db.Get([]byte("k"), 12)
	if err != nil || got.Point.Kind != storageleveldbpoint.Value || got.Point.Sequence != 12 || got.Source != storageleveldbrecoveredpoint.SourceWAL || got.FileNumber != 3 || got.Point.Value == nil || len(got.Point.Value) != 0 {
		t.Fatalf("empty WAL value=%+v,%v", got, err)
	}
	got.Point.Value = []byte("caller mutation")
	again, err := db.Get([]byte("k"), 12)
	if err != nil || again.Point.Kind != storageleveldbpoint.Value || again.Point.Value == nil || len(again.Point.Value) != 0 {
		t.Fatalf("detached WAL value=%+v,%v", again, err)
	}
	miss, err := db.Get([]byte("missing"), 12)
	if err != nil || !reflect.DeepEqual(miss, storageleveldbrecoveredpoint.Result{}) {
		t.Fatalf("miss=%+v,%v", miss, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if got, err := db.Get([]byte("k"), ^uint64(0)); err != fs.ErrClosed || !reflect.DeepEqual(got, storageleveldbrecoveredpoint.Result{}) {
		t.Fatalf("closed get=%+v,%v", got, err)
	}
	if got := db.LastSequence(); got != 12 {
		t.Fatalf("closed LastSequence=%d", got)
	}
}

func TestManifestOnlySnapshotAndZeroDB(t *testing.T) {
	directory := testDirectory(t, false)
	db, err := Open(directory, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if db.LastSequence() != 5 {
		t.Fatalf("LastSequence=%d", db.LastSequence())
	}
	got, err := db.Get([]byte("missing"), 5)
	if err != nil || !reflect.DeepEqual(got, storageleveldbrecoveredpoint.Result{}) {
		t.Fatalf("Get=%+v,%v", got, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	var zero DB
	if zero.LastSequence() != 0 {
		t.Fatalf("zero LastSequence=%d", zero.LastSequence())
	}
	if err := zero.Close(); err != nil {
		t.Fatal(err)
	}
	if got, err := zero.Get(nil, ^uint64(0)); err != fs.ErrClosed || !reflect.DeepEqual(got, storageleveldbrecoveredpoint.Result{}) {
		t.Fatalf("zero Get=%+v,%v", got, err)
	}
}

func TestOpenFailureReturnsZeroDBAndPreservesError(t *testing.T) {
	directory := testDirectory(t, false)
	directory["CURRENT"] = &fstest.MapFile{Data: []byte("BROKEN\n"), Mode: 0o600}
	_, wantErr := storageleveldbdirectoryrecovery.Recover(directory, bytewiseComparator, testLimits())
	db, err := Open(directory, testLimits())
	if err != wantErr || db.state != nil || db.LastSequence() != 0 {
		t.Fatalf("Open=(%+v,%v), lower=%v", db, err, wantErr)
	}
}

func TestConcurrentGetsShareStableRecoveredState(t *testing.T) {
	directory := testDirectory(t, true)
	db, err := Open(directory, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	const workers = 32
	var wait sync.WaitGroup
	errorsSeen := make(chan error, workers)
	for range workers {
		wait.Add(1)
		go func() {
			defer wait.Done()
			got, err := db.Get([]byte("k"), 12)
			if err != nil {
				errorsSeen <- err
				return
			}
			if got.Point.Kind != storageleveldbpoint.Value || got.Point.Sequence != 12 || got.FileNumber != 3 {
				errorsSeen <- errors.New("concurrent read mismatch")
			}
		}()
	}
	wait.Wait()
	close(errorsSeen)
	for err := range errorsSeen {
		t.Error(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func FuzzOpenRefusalDoesNotPublish(f *testing.F) {
	f.Add([]byte("broken"))
	f.Add([]byte("MANIFEST-7"))
	f.Fuzz(func(t *testing.T, current []byte) {
		if len(current) > 256 {
			t.Skip()
		}
		directory := testDirectory(t, false)
		directory["CURRENT"] = &fstest.MapFile{Data: append(append([]byte(nil), current...), '\n')}
		db, err := Open(directory, testLimits())
		if bytes.Equal(current, []byte("MANIFEST-7")) {
			if err != nil || db.LastSequence() != 5 {
				t.Fatalf("valid Open=(%+v,%v)", db, err)
			}
			if err := db.Close(); err != nil {
				t.Fatal(err)
			}
			return
		}
		if err == nil || db.state != nil || db.LastSequence() != 0 {
			t.Fatalf("Open=(%+v,%v)", db, err)
		}
		if result, getErr := db.Get(nil, ^uint64(0)); getErr != fs.ErrClosed || !reflect.DeepEqual(result, storageleveldbrecoveredpoint.Result{}) {
			t.Fatalf("refused DB Get=(%+v,%v)", result, getErr)
		}
	})
}
