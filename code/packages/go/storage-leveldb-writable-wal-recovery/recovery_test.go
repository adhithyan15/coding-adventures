package storageleveldbwritablewalrecovery

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"testing/fstest"
	"time"

	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
)

type activeFile struct {
	mu            sync.Mutex
	closed, syncs int
	closeErr      error
}

func (f *activeFile) Read([]byte) (int, error)   { return 0, io.EOF }
func (f *activeFile) Stat() (fs.FileInfo, error) { return activeInfo{}, nil }
func (f *activeFile) Close() error {
	f.mu.Lock()
	f.closed++
	err := f.closeErr
	f.mu.Unlock()
	return err
}
func (f *activeFile) ReadAt([]byte, int64) (int, error)      { return 0, io.EOF }
func (f *activeFile) WriteAt(p []byte, _ int64) (int, error) { return len(p), nil }
func (f *activeFile) Truncate(int64) error                   { return nil }
func (f *activeFile) Sync() error                            { f.mu.Lock(); f.syncs++; f.mu.Unlock(); return nil }

type activeInfo struct{}

func (activeInfo) Name() string       { return "000002.log" }
func (activeInfo) Size() int64        { return 0 }
func (activeInfo) Mode() fs.FileMode  { return 0600 }
func (activeInfo) ModTime() time.Time { return time.Time{} }
func (activeInfo) IsDir() bool        { return false }
func (activeInfo) Sys() any           { return nil }

func limits() storageleveldbwalfilerecovery.Limits {
	return storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 1024, MaxOperations: 32, MaxFieldBytes: 128}
}

func TestRecoverReplaysPrefixAndOpensNewestOnce(t *testing.T) {
	directory := fstest.MapFS{"000001.log": &fstest.MapFile{Data: nil}}
	active := &activeFile{}
	calls := 0
	got, receipt, err := Recover(directory, []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}, 7, limits(), func(name string) (fs.File, error) {
		calls++
		if name != "000002.log" {
			t.Fatalf("opened %q", name)
		}
		return active, nil
	})
	if err != nil {
		t.Fatal(err)
	}
	if calls != 1 || len(got.Earlier.Runs) != 1 || got.ActiveLog.Name != "000002.log" || got.Writer == nil || receipt.Stage == 0 {
		t.Fatalf("runs=%d active=%q writer=%v receipt=%+v calls=%d", len(got.Earlier.Runs), got.ActiveLog.Name, got.Writer != nil, receipt, calls)
	}
	if err := got.Close(); err != nil {
		t.Fatal(err)
	}
	copy := got
	if err := copy.Close(); err != nil || active.closed != 1 {
		t.Fatalf("close err=%v count=%d", err, active.closed)
	}
}

func TestRecoverCloseCopyPreservesFirstError(t *testing.T) {
	active := &activeFile{closeErr: errors.New("close failed")}
	got, _, err := Recover(fstest.MapFS{}, []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}}, 0, limits(), func(string) (fs.File, error) { return active, nil })
	if err != nil {
		t.Fatal(err)
	}
	copy := got
	first := copy.Close()
	second := got.Close()
	if first == nil || second == nil || !errors.Is(first, active.closeErr) || !errors.Is(second, first) || active.closed != 1 {
		t.Fatalf("first=%v second=%v closes=%d", first, second, active.closed)
	}
}

func TestRecoverRefusesBeforeIOAndCleansRestoreFailure(t *testing.T) {
	for _, logs := range [][]storageleveldbwalcatalog.Log{nil, {{Number: 2, Name: "x"}, {Number: 1, Name: "y"}}, {{Number: 0, Name: "x"}}} {
		calls := 0
		_, _, err := Recover(fstest.MapFS{}, logs, 1, limits(), func(string) (fs.File, error) { calls++; return nil, errors.New("opened") })
		if err == nil || calls != 0 {
			t.Fatalf("logs=%v err=%v calls=%d", logs, err, calls)
		}
	}
	active := &activeFile{}
	_, receipt, err := Recover(fstest.MapFS{}, []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}}, ^uint64(0), limits(), func(string) (fs.File, error) { return active, nil })
	if err == nil || receipt.Stage != 0 || active.closed != 1 {
		t.Fatalf("err=%v receipt=%+v closes=%d", err, receipt, active.closed)
	}
}

func TestRecoverRootOwnsNewestWALAndLeavesRootUsable(t *testing.T) {
	if got, _, err := RecoverRoot(nil, nil, 0, limits()); got.Writer != nil || !errors.Is(err, ErrNilDirectory) {
		t.Fatalf("nil root=(%+v,%v)", got, err)
	}

	path := t.TempDir()
	if err := os.WriteFile(filepath.Join(path, "000002.log"), nil, 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	got, receipt, err := RecoverRoot(root, []storageleveldbwalcatalog.Log{{Number: 2, Name: "000002.log"}}, 7, limits())
	if err != nil || got.ActiveLog.Name != "000002.log" || got.ActiveLog.Number != 2 || got.Writer == nil || receipt.Stage != storageleveldbwaltailrestore.StageReady {
		t.Fatalf("RecoverRoot=(%+v,%+v,%v)", got, receipt, err)
	}
	sequence, err := got.Writer.LastSequence()
	if err != nil || sequence != 7 {
		t.Fatalf("LastSequence=(%d,%v), want 7", sequence, err)
	}
	if err := got.Close(); err != nil {
		t.Fatal(err)
	}
	file, err := root.Open("000002.log")
	if err != nil {
		t.Fatalf("root after recovered Close: %v", err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRecoverRootPreservesActiveOpenErrors(t *testing.T) {
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	got, receipt, err := RecoverRoot(root, []storageleveldbwalcatalog.Log{{Number: 2, Name: "000002.log"}}, 0, limits())
	if got.Writer != nil || receipt.Stage != 0 || !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("RecoverRoot=(%+v,%+v,%v), want missing-file refusal", got, receipt, err)
	}
}

func FuzzRecoverValidation(f *testing.F) {
	f.Add(uint64(0), uint64(0))
	f.Add(uint64(1), uint64(1))
	f.Fuzz(func(t *testing.T, first, second uint64) {
		logs := []storageleveldbwalcatalog.Log{{Number: first, Name: "000001.log"}, {Number: second, Name: "000002.log"}}
		_, _, _ = Recover(nil, logs, 0, limits(), func(string) (fs.File, error) { t.Fatal("opener called"); return nil, nil })
	})
}
