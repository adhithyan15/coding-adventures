package storageleveldbwritablewalrecovery

import (
	"bytes"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"testing/fstest"
	"time"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
)

type activeFile struct {
	mu            sync.Mutex
	closed, syncs int
	stats         int
	reads         int
	truncates     int
	data          []byte
	closeErr      error
}

func (f *activeFile) Read([]byte) (int, error) { return 0, io.EOF }
func (f *activeFile) Stat() (fs.FileInfo, error) {
	f.mu.Lock()
	size := int64(len(f.data))
	f.stats++
	f.mu.Unlock()
	return activeInfo{size: size}, nil
}
func (f *activeFile) Close() error {
	f.mu.Lock()
	f.closed++
	err := f.closeErr
	f.mu.Unlock()
	return err
}
func (f *activeFile) ReadAt(destination []byte, offset int64) (int, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.reads++
	if offset < 0 {
		return 0, errors.New("negative offset")
	}
	if offset >= int64(len(f.data)) {
		return 0, io.EOF
	}
	n := copy(destination, f.data[offset:])
	if n != len(destination) {
		return n, io.EOF
	}
	return n, nil
}
func (f *activeFile) WriteAt(p []byte, _ int64) (int, error) { return len(p), nil }
func (f *activeFile) Truncate(size int64) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.truncates++
	if size < 0 || size > int64(len(f.data)) {
		return errors.New("invalid truncate size")
	}
	f.data = bytes.Clone(f.data[:size])
	return nil
}
func (f *activeFile) Sync() error { f.mu.Lock(); f.syncs++; f.mu.Unlock(); return nil }

type activeInfo struct{ size int64 }

func (activeInfo) Name() string       { return "000002.log" }
func (info activeInfo) Size() int64   { return info.size }
func (activeInfo) Mode() fs.FileMode  { return 0600 }
func (activeInfo) ModTime() time.Time { return time.Time{} }
func (activeInfo) IsDir() bool        { return false }
func (activeInfo) Sys() any           { return nil }

func limits() storageleveldbwalfilerecovery.Limits {
	return storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 1024, MaxOperations: 32, MaxFieldBytes: 128}
}

func isZeroRecovered(recovered Recovered) bool {
	return recovered.Earlier.Runs == nil && recovered.Earlier.LastSequence == 0 && !recovered.Earlier.HasSequence &&
		recovered.ActiveLog == (storageleveldbwalcatalog.Log{}) && recovered.Writer == nil && recovered.active == nil
}

func batchFrame(t *testing.T, sequence uint64, operations ...storageleveldbwritebatch.Operation) []byte {
	t.Helper()
	batch, err := storageleveldbwritebatch.Encode(storageleveldbwritebatch.Batch{Sequence: sequence, Operations: operations}, 32, 128)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, batch)
	if err != nil {
		t.Fatal(err)
	}
	return frame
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
	if calls != 1 || active.stats != 1 || len(got.Earlier.Runs) != 1 || got.ActiveLog.Name != "000002.log" || got.Writer == nil || receipt.Stage == 0 {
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

type countingFS struct {
	fs.FS
	opens int
}

func (directory *countingFS) Open(name string) (fs.File, error) {
	directory.opens++
	return directory.FS.Open(name)
}

func TestRecoverWithBudgetPreflightOrderAndNoOpen(t *testing.T) {
	directory := &countingFS{FS: fstest.MapFS{
		"000001.log": &fstest.MapFile{},
	}}
	ordered := []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}
	calls := 0
	_, receipt, err := RecoverWithBudget(directory, ordered, 0, limits(), func(string) (fs.File, error) {
		calls++
		return &activeFile{}, nil
	}, storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 1})
	if err != storageleveldbwalcatalogrecovery.ErrSelectedFileLimit || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects || calls != 0 || directory.opens != 0 {
		t.Fatalf("selected count preflight err=%v receipt=%+v opener=%d directory=%d", err, receipt, calls, directory.opens)
	}

	unsorted := []storageleveldbwalcatalog.Log{{Number: 2, Name: "000002.log"}, {Number: 1, Name: "000001.log"}}
	_, _, err = RecoverWithBudget(directory, unsorted, 0, limits(), func(string) (fs.File, error) { calls++; return nil, nil }, storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 2})
	if err != ErrLogOrder || calls != 0 || directory.opens != 0 {
		t.Fatalf("under-cap order refusal err=%v opener=%d directory=%d", err, calls, directory.opens)
	}
	_, _, err = RecoverWithBudget(nil, ordered, 0, limits(), nil, storageleveldbwalcatalogrecovery.Budget{})
	if err != ErrNilDirectory {
		t.Fatalf("nil directory precedence=%v", err)
	}
	_, _, err = RecoverWithBudget(directory, ordered, 0, limits(), nil, storageleveldbwalcatalogrecovery.Budget{})
	if err != ErrNilOpenFunc {
		t.Fatalf("nil opener precedence=%v", err)
	}
	_, _, err = RecoverWithBudget(directory, nil, 0, limits(), func(string) (fs.File, error) { t.Fatal("empty list opened"); return nil, nil }, storageleveldbwalcatalogrecovery.Budget{})
	if err != ErrNoLogs {
		t.Fatalf("empty-list precedence=%v", err)
	}
}

func TestRecoverWithBudgetPrefixFailurePreventsActiveOpen(t *testing.T) {
	directory := fstest.MapFS{}
	activeCalls := 0
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}
	budget := storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 2}
	got, receipt, err := RecoverWithBudget(directory, logs, 0, limits(), func(string) (fs.File, error) {
		activeCalls++
		return &activeFile{}, nil
	}, budget)
	var failure *storageleveldbwalcatalogrecovery.FileError
	if !errors.As(err, &failure) || failure.Log != logs[0] || failure.Stage != storageleveldbwalcatalogrecovery.StageOpen ||
		!isZeroRecovered(got) || receipt != (storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}) || activeCalls != 0 {
		t.Fatalf("prefix failure opened active or leaked result=(%+v,%+v,%v) active calls=%d", got, receipt, err, activeCalls)
	}
}

func TestRecoverWithBudgetZeroAdmitsEmptyPrefixAndActive(t *testing.T) {
	directory := fstest.MapFS{"000001.log": &fstest.MapFile{Data: nil}}
	active := &activeFile{}
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}
	got, receipt, err := RecoverWithBudget(directory, logs, 0, limits(), func(string) (fs.File, error) { return active, nil }, storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 2})
	if err != nil || len(got.Earlier.Runs) != 1 || got.Earlier.Runs[0].File.Run.Len() != 0 || got.Writer == nil || receipt != (storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageReady}) {
		t.Fatalf("zero empty catalog=(%+v,%+v,%v)", got, receipt, err)
	}
	if active.stats != 1 || active.reads != 0 || active.truncates != 0 || active.syncs != 1 {
		t.Fatalf("zero empty effects stat/read/truncate/sync=%d/%d/%d/%d", active.stats, active.reads, active.truncates, active.syncs)
	}
}

func TestRecoverWithBudgetActiveFileLimitRefusesBeforeRead(t *testing.T) {
	activeBytes := batchFrame(t, 5, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("value")})
	directory := fstest.MapFS{"000001.log": &fstest.MapFile{Data: nil}}
	active := &activeFile{data: bytes.Clone(activeBytes), closeErr: errors.New("cleanup refused")}
	calls := 0
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}
	budget := storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 2, MaxFileBytes: uint64(len(activeBytes) - 1), MaxTotalBytes: uint64(len(activeBytes)), MaxOperationsPerFile: 1, MaxRetainedEntries: 1}
	got, receipt, err := RecoverWithBudget(directory, logs, 0, limits(), func(string) (fs.File, error) {
		calls++
		return active, nil
	}, budget)
	var fileFailure *storageleveldbwalcatalogrecovery.FileError
	if !errors.As(err, &fileFailure) || fileFailure.Log != logs[1] || fileFailure.Stage != storageleveldbwalcatalogrecovery.StageBudget || fileFailure.Err != storageleveldbwalcatalogrecovery.ErrFileByteLimit ||
		!isZeroRecovered(got) || receipt != (storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}) {
		t.Fatalf("active byte refusal=(%+v,%+v,%v)", got, receipt, err)
	}
	if calls != 1 || active.stats != 1 || active.closed != 1 || active.reads != 0 || active.truncates != 0 || active.syncs != 0 {
		t.Fatalf("active byte refusal custody calls=%d stat=%d close=%d read=%d truncate=%d sync=%d", calls, active.stats, active.closed, active.reads, active.truncates, active.syncs)
	}
}

func TestRecoverWithBudgetCumulativeBytesUsePrefixUsage(t *testing.T) {
	prefixBytes := batchFrame(t, 1, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("prefix"), Value: []byte("v")})
	activeBytes := batchFrame(t, 2, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("v")})
	directory := fstest.MapFS{"000001.log": &fstest.MapFile{Data: prefixBytes}}
	active := &activeFile{data: bytes.Clone(activeBytes)}
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}
	budget := storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 2, MaxFileBytes: uint64(max(len(prefixBytes), len(activeBytes))), MaxTotalBytes: uint64(len(prefixBytes) + len(activeBytes) - 1), MaxOperationsPerFile: 1, MaxRetainedEntries: 2}
	got, receipt, err := RecoverWithBudget(directory, logs, 0, limits(), func(string) (fs.File, error) { return active, nil }, budget)
	var fileFailure *storageleveldbwalcatalogrecovery.FileError
	if !errors.As(err, &fileFailure) || fileFailure.Log != logs[1] || fileFailure.Stage != storageleveldbwalcatalogrecovery.StageBudget || fileFailure.Err != storageleveldbwalcatalogrecovery.ErrTotalByteLimit ||
		!isZeroRecovered(got) || receipt != (storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}) {
		t.Fatalf("cumulative byte refusal=(%+v,%+v,%v)", got, receipt, err)
	}
	if active.stats != 1 || active.closed != 1 || active.reads != 0 || active.truncates != 0 || active.syncs != 0 {
		t.Fatalf("cumulative refusal active stat/close/read/truncate/sync=%d/%d/%d/%d/%d", active.stats, active.closed, active.reads, active.truncates, active.syncs)
	}
}

func TestRecoverWithBudgetThreadsRemainingEntriesIntoActiveRestore(t *testing.T) {
	prefixBytes := batchFrame(t, 1, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("prefix"), Value: []byte("v")})
	activeBytes := batchFrame(t, 2, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("v")})
	directory := fstest.MapFS{"000001.log": &fstest.MapFile{Data: prefixBytes}}
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}
	active := &activeFile{data: bytes.Clone(activeBytes)}
	budget := storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 2, MaxFileBytes: uint64(len(activeBytes)), MaxTotalBytes: uint64(len(prefixBytes) + len(activeBytes)), MaxOperationsPerFile: 1, MaxRetainedEntries: 1}
	got, receipt, err := RecoverWithBudget(directory, logs, 0, limits(), func(name string) (fs.File, error) {
		if name != logs[1].Name {
			t.Fatalf("opened nonactive name %q", name)
		}
		return active, nil
	}, budget)
	if err != storageleveldbwaltailrestore.ErrRetainedEntryLimit || !isZeroRecovered(got) || receipt != (storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}) {
		t.Fatalf("remaining-entry refusal=(%+v,%+v,%v)", got, receipt, err)
	}
	if active.stats != 1 || active.closed != 1 || active.reads == 0 || active.truncates != 0 || active.syncs != 0 {
		t.Fatalf("entry refusal active stat/close/read/truncate/sync=%d/%d/%d/%d/%d", active.stats, active.closed, active.reads, active.truncates, active.syncs)
	}
}

func TestRecoverWithBudgetActiveOperationLimitRefusesBeforeMutation(t *testing.T) {
	activeBytes := batchFrame(t, 2, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("v")})
	directory := fstest.MapFS{"000001.log": &fstest.MapFile{Data: nil}}
	active := &activeFile{data: bytes.Clone(activeBytes)}
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}
	budget := storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 2, MaxFileBytes: uint64(len(activeBytes)), MaxTotalBytes: uint64(len(activeBytes)), MaxOperationsPerFile: 0, MaxRetainedEntries: 1}
	got, receipt, err := RecoverWithBudget(directory, logs, 0, limits(), func(string) (fs.File, error) { return active, nil }, budget)
	if err != storageleveldbwalfilerecovery.ErrEntryLimit || !isZeroRecovered(got) || receipt != (storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}) {
		t.Fatalf("active operation refusal=(%+v,%+v,%v)", got, receipt, err)
	}
	if active.stats != 1 || active.closed != 1 || active.reads == 0 || active.truncates != 0 || active.syncs != 0 {
		t.Fatalf("operation refusal active stat/close/read/truncate/sync=%d/%d/%d/%d/%d", active.stats, active.closed, active.reads, active.truncates, active.syncs)
	}
}

func TestRecoverWithBudgetRunsThroughActiveWriterAtExactCaps(t *testing.T) {
	prefixBytes := batchFrame(t, 1, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("prefix"), Value: []byte("v")})
	activeBytes := batchFrame(t, 2, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: []byte("value")})
	directory := fstest.MapFS{"000001.log": &fstest.MapFile{Data: prefixBytes}}
	active := &activeFile{data: bytes.Clone(activeBytes)}
	logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}
	budget := storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 2, MaxFileBytes: uint64(max(len(prefixBytes), len(activeBytes))), MaxTotalBytes: uint64(len(prefixBytes) + len(activeBytes)), MaxOperationsPerFile: 1, MaxRetainedEntries: 2}
	got, receipt, err := RecoverWithBudget(directory, logs, 0, limits(), func(name string) (fs.File, error) {
		if name != logs[1].Name {
			t.Fatalf("opened nonactive name %q", name)
		}
		return active, nil
	}, budget)
	if err != nil || len(got.Earlier.Runs) != 1 || got.Earlier.Runs[0].File.Run.Len() != 1 || got.ActiveLog != logs[1] || got.Writer == nil || receipt.Stage != storageleveldbwaltailrestore.StageReady {
		t.Fatalf("exact capped open=(%+v,%+v,%v)", got, receipt, err)
	}
	value, err := got.Writer.Get([]byte("active"))
	if err != nil || !bytes.Equal(value.Value, []byte("value")) {
		t.Fatalf("active value=%+v err=%v", value, err)
	}
	if active.stats != 1 || active.reads == 0 || active.syncs != 1 {
		t.Fatalf("active stat/read/sync=%d/%d/%d", active.stats, active.reads, active.syncs)
	}
	if err := got.Close(); err != nil || active.closed != 1 {
		t.Fatalf("owner close err=%v closes=%d", err, active.closed)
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

func FuzzRecoverWithBudgetPrefixActive(f *testing.F) {
	for mode := uint8(0); mode < 6; mode++ {
		f.Add(mode, []byte("value"))
	}
	f.Fuzz(func(t *testing.T, mode uint8, value []byte) {
		if len(value) > 48 {
			value = value[:48]
		}
		prefixBytes := batchFrame(t, 1, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("prefix"), Value: bytes.Clone(value)})
		activeBytes := batchFrame(t, 2, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("active"), Value: bytes.Clone(value)})
		directory := fstest.MapFS{"000001.log": &fstest.MapFile{Data: prefixBytes}}
		active := &activeFile{data: bytes.Clone(activeBytes)}
		logs := []storageleveldbwalcatalog.Log{{Number: 1, Name: "000001.log"}, {Number: 2, Name: "000002.log"}}
		budget := storageleveldbwalcatalogrecovery.Budget{
			MaxSelectedFiles:     2,
			MaxFileBytes:         uint64(max(len(prefixBytes), len(activeBytes))),
			MaxTotalBytes:        uint64(len(prefixBytes) + len(activeBytes)),
			MaxOperationsPerFile: 1,
			MaxRetainedEntries:   2,
		}
		wantErr := error(nil)
		switch mode % 6 {
		case 1:
			budget.MaxSelectedFiles = 1
			wantErr = storageleveldbwalcatalogrecovery.ErrSelectedFileLimit
		case 2:
			budget.MaxFileBytes = uint64(len(prefixBytes) - 1)
			wantErr = storageleveldbwalcatalogrecovery.ErrFileByteLimit
		case 3:
			budget.MaxTotalBytes--
			wantErr = storageleveldbwalcatalogrecovery.ErrTotalByteLimit
		case 4:
			budget.MaxOperationsPerFile = 0
			wantErr = storageleveldbwalfilerecovery.ErrEntryLimit
		case 5:
			budget.MaxRetainedEntries = 1
			wantErr = storageleveldbwaltailrestore.ErrRetainedEntryLimit
		}
		activeOpens := 0
		got, receipt, err := RecoverWithBudget(directory, logs, 0, limits(), func(name string) (fs.File, error) {
			activeOpens++
			if name != logs[1].Name {
				t.Fatalf("active name=%q", name)
			}
			return active, nil
		}, budget)
		if wantErr != nil {
			if !errors.Is(err, wantErr) || !isZeroRecovered(got) || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects {
				t.Fatalf("mode %d refusal=(%+v,%+v,%v), want %v", mode%6, got, receipt, err, wantErr)
			}
			if mode%6 == 3 {
				if activeOpens != 1 || active.reads != 0 || active.truncates != 0 || active.syncs != 0 {
					t.Fatalf("aggregate byte refusal active open/read/truncate/sync=%d/%d/%d/%d", activeOpens, active.reads, active.truncates, active.syncs)
				}
			} else if mode%6 == 5 {
				if activeOpens != 1 || active.reads == 0 || active.truncates != 0 || active.syncs != 0 {
					t.Fatalf("entry refusal active open/read/truncate/sync=%d/%d/%d/%d", activeOpens, active.reads, active.truncates, active.syncs)
				}
			} else if activeOpens != 0 {
				t.Fatalf("prefix refusal mode %d opened active WAL %d times", mode%6, activeOpens)
			}
			return
		}
		if err != nil || len(got.Earlier.Runs) != 1 || got.Writer == nil || got.ActiveLog != logs[1] || receipt.Stage != storageleveldbwaltailrestore.StageReady || activeOpens != 1 {
			t.Fatalf("exact mode open=(%+v,%+v,%v) active=%d", got, receipt, err, activeOpens)
		}
		prefixRead, prefixErr := got.Earlier.Runs[0].File.Run.Get([]byte("prefix"), 1)
		if prefixErr != nil || prefixRead.Kind == 0 || prefixRead.Sequence != 1 || !bytes.Equal(prefixRead.Value, value) {
			t.Fatalf("mode %d prefix Get=(%+v,%v)", mode%6, prefixRead, prefixErr)
		}
		activeRead, activeErr := got.Writer.Get([]byte("active"))
		if activeErr != nil || activeRead.Kind == 0 || activeRead.Sequence != 2 || !bytes.Equal(activeRead.Value, value) {
			t.Fatalf("mode %d active Get=(%+v,%v)", mode%6, activeRead, activeErr)
		}
		if err := got.Close(); err != nil {
			t.Fatal(err)
		}
	})
}

func FuzzRecoverValidation(f *testing.F) {
	f.Add(uint64(0), uint64(0))
	f.Add(uint64(1), uint64(1))
	f.Fuzz(func(t *testing.T, first, second uint64) {
		logs := []storageleveldbwalcatalog.Log{{Number: first, Name: "000001.log"}, {Number: second, Name: "000002.log"}}
		_, _, _ = Recover(nil, logs, 0, limits(), func(string) (fs.File, error) { t.Fatal("opener called"); return nil, nil })
	})
}
