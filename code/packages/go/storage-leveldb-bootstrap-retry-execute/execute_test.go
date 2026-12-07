package storageleveldbbootstrapretryexecute

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"testing"
	"time"

	storageleveldbbootstrapassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbbootstrapretryplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-retry-plan"
)

var errInjected = errors.New("injected effect error")

func TestApplyEmptyDirectoryAndAlreadyPublished(t *testing.T) {
	dir := newMemoryDirectory(0)
	receipt, err := Apply(emptySnapshot(), 1024, 128, dir)
	if err != nil {
		t.Fatal(err)
	}
	if !receipt.ReadyForOpen || !receipt.CurrentPublished || !receipt.CurrentMayBeVisible {
		t.Fatalf("unexpected receipt: %+v", receipt)
	}
	current, ok := dir.files[storageleveldbbootstrapplan.CurrentName]
	if !ok || !bytes.Equal(current.data, canonicalCurrent(t)) {
		t.Fatalf("CURRENT not published canonically: %q", current.data)
	}
	snapshot := dir.snapshot()
	second := newMemoryDirectory(0)
	second.files = dir.files
	receipt, err = Apply(snapshot, 1024, 128, second)
	if err != nil || !receipt.ReadyForOpen || !receipt.CurrentMayBeVisible || receipt.CurrentPublished {
		t.Fatalf("published projection receipt=%+v err=%v", receipt, err)
	}
}

func TestApplyPreservesFirstErrorAndResumesEveryInterruptedEffect(t *testing.T) {
	baseline := newMemoryDirectory(0)
	if _, err := Apply(emptySnapshot(), 1024, 128, baseline); err != nil {
		t.Fatal(err)
	}
	steps := baseline.step
	if steps < 12 {
		t.Fatalf("expected meaningful effect sequence, got %d", steps)
	}
	for failAt := 1; failAt <= steps; failAt++ {
		t.Run(fmt.Sprint(failAt), func(t *testing.T) {
			dir := newMemoryDirectory(failAt)
			receipt, err := Apply(emptySnapshot(), 1024, 128, dir)
			if !errors.Is(err, errInjected) || err != errInjected {
				t.Fatalf("error=%v, want exact injected error", err)
			}
			if receipt.CompletedActions != failAt-1 || receipt.Failure.Kind == 0 || receipt.LastAttempt.Kind != receipt.Failure.Kind {
				t.Fatalf("incorrect first failure receipt: %+v", receipt)
			}
			if open := dir.openFiles(); open != 0 {
				t.Fatalf("failure leaked %d handles", open)
			}
			if receipt.CleanupCloseError != nil {
				t.Fatalf("unexpected cleanup error: %v", receipt.CleanupCloseError)
			}
			snapshot := dir.snapshot()
			resume := newMemoryDirectory(0)
			resume.files = dir.files
			finished, resumeErr := Apply(snapshot, 1024, 128, resume)
			if resumeErr != nil || !finished.ReadyForOpen {
				t.Fatalf("resume receipt=%+v err=%v", finished, resumeErr)
			}
		})
	}
}

func TestApplyRejectsUnrecognizedWithoutEffects(t *testing.T) {
	snapshot := emptySnapshot()
	snapshot.Entries = append(snapshot.Entries, "000007.log")
	dir := newMemoryDirectory(0)
	_, err := Apply(snapshot, 1024, 128, dir)
	if !errors.Is(err, storageleveldbbootstrapretryplan.ErrUnrecognized) {
		t.Fatalf("error=%v", err)
	}
	if dir.step != 0 || len(dir.files) != 0 {
		t.Fatalf("unrecognized snapshot caused effects: %+v", dir)
	}
}

func TestApplyVerifiesExistingBytesBeforeAnyWrite(t *testing.T) {
	canonical, err := storageleveldbbootstrapplan.Compose(1024, 128)
	if err != nil {
		t.Fatal(err)
	}
	prefix := bytes.Clone(canonical.Manifest[:7])
	snapshot := emptySnapshot()
	snapshot.Entries = append(snapshot.Entries, storageleveldbbootstrapplan.ManifestName)
	snapshot.Manifest = storageleveldbbootstrapassess.File{Present: true, Regular: true, Data: bytes.Clone(prefix)}
	dir := newMemoryDirectory(0)
	dir.files[storageleveldbbootstrapplan.ManifestName] = &memoryFile{owner: dir, data: []byte("changed"), closed: true}
	receipt, err := Apply(snapshot, 1024, 128, dir)
	if err != ErrBytesChanged || receipt.CompletedActions != 0 {
		t.Fatalf("receipt=%+v err=%v callbacks=%d", receipt, err, dir.step)
	}
	if !bytes.Equal(dir.files[storageleveldbbootstrapplan.ManifestName].data, []byte("changed")) {
		t.Fatal("mismatched existing entry was changed")
	}
}

func TestApplyWritesOnlyObservedManifestSuffix(t *testing.T) {
	canonical, err := storageleveldbbootstrapplan.Compose(1024, 128)
	if err != nil {
		t.Fatal(err)
	}
	prefix := bytes.Clone(canonical.Manifest[:11])
	snapshot := emptySnapshot()
	snapshot.Entries = append(snapshot.Entries, storageleveldbbootstrapplan.ManifestName)
	snapshot.Manifest = storageleveldbbootstrapassess.File{Present: true, Regular: true, Data: bytes.Clone(prefix)}
	dir := newMemoryDirectory(0)
	dir.files[storageleveldbbootstrapplan.ManifestName] = &memoryFile{owner: dir, data: bytes.Clone(prefix), closed: true}
	receipt, err := Apply(snapshot, 1024, 128, dir)
	if err != nil || !receipt.ReadyForOpen {
		t.Fatalf("receipt=%+v err=%v", receipt, err)
	}
	if !bytes.Equal(dir.files[storageleveldbbootstrapplan.ManifestName].data, canonical.Manifest) {
		t.Fatalf("manifest mismatch: %x", dir.files[storageleveldbbootstrapplan.ManifestName].data)
	}
}

func FuzzApplyFailureThenResume(f *testing.F) {
	for _, seed := range []byte{0, 1, 2, 3, 4, 5, 6, 14, 20, 255} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, seed byte) {
		first := newMemoryDirectory(int(seed%14) + 1)
		receipt, err := Apply(emptySnapshot(), 1024, 128, first)
		if err == nil || receipt.Failure.Kind == 0 {
			t.Fatalf("seed %d did not interrupt", seed)
		}
		resume := newMemoryDirectory(0)
		resume.files = first.files
		finished, err := Apply(first.snapshot(), 1024, 128, resume)
		if err != nil || !finished.ReadyForOpen {
			t.Fatalf("seed %d retry receipt=%+v err=%v", seed, finished, err)
		}
	})
}

func TestApplyReturnsRawCallbackAndCloseErrors(t *testing.T) {
	dir := newMemoryDirectory(0)
	dir.failMethod = "sync-dir"
	receipt, err := Apply(emptySnapshot(), 1024, 128, dir)
	if err != errInjected {
		t.Fatalf("got %v, want exact raw callback error", err)
	}
	if receipt.CleanupCloseError != nil {
		t.Fatalf("no held handle at first namespace sync, got cleanup error %v", receipt.CleanupCloseError)
	}

	dir = newMemoryDirectory(0)
	dir.failMethod = "write"
	dir.failAt = 1
	dir.closeError = errors.New("close cleanup error")
	receipt, err = Apply(emptySnapshot(), 1024, 128, dir)
	if err != errInjected || receipt.CleanupCloseError != dir.closeError {
		t.Fatalf("error=%v cleanup=%v", err, receipt.CleanupCloseError)
	}
}

func TestApplyRetainsNonNilHandleReturnedWithError(t *testing.T) {
	dir := newMemoryDirectory(0)
	dir.failMethod = "create"
	dir.failAt = 1
	receipt, err := Apply(emptySnapshot(), 1024, 128, dir)
	if err != errInjected || receipt.CleanupCloseError != nil {
		t.Fatalf("error=%v cleanup=%v", err, receipt.CleanupCloseError)
	}
	if dir.openFiles() != 0 || dir.files[storageleveldbbootstrapplan.ManifestName].closes != 1 {
		t.Fatalf("callback-returned handle was not closed once: %+v", dir.files)
	}
}

func TestApplyReportsUncertainNoReplacePublication(t *testing.T) {
	dir := newMemoryDirectory(0)
	dir.failMethod = "publish"
	receipt, err := Apply(emptySnapshot(), 1024, 128, dir)
	if err != errInjected {
		t.Fatalf("error=%v, want injected publication error", err)
	}
	if !receipt.CurrentMayBeVisible || receipt.CurrentPublished || receipt.Failure.Kind != storageleveldbbootstrapretryplan.OperationPublishNoReplace {
		t.Fatalf("incorrect uncertain publication receipt: %+v", receipt)
	}
	if _, exists := dir.files[storageleveldbbootstrapplan.CurrentName]; !exists {
		t.Fatal("fake publication should have moved CURRENT before returning its error")
	}
}

func TestApplyHandlesTypedNilFileResults(t *testing.T) {
	dir := typedNilDirectory{openErr: errInjected}
	_, err := Apply(emptySnapshot(), 1024, 128, dir)
	if err != errInjected {
		t.Fatalf("typed nil plus error returned %v", err)
	}
	dir.openErr = nil
	_, err = Apply(emptySnapshot(), 1024, 128, dir)
	if err != ErrNilFile {
		t.Fatalf("typed nil without error returned %v", err)
	}
	dir.openErr = errInjected
	dir.openTypedNil = true
	snapshot := emptySnapshot()
	snapshot.Entries = append(snapshot.Entries, storageleveldbbootstrapplan.ManifestName)
	snapshot.Manifest = storageleveldbbootstrapassess.File{Present: true, Regular: true, Data: []byte{}}
	_, err = Apply(snapshot, 1024, 128, dir)
	if err != errInjected {
		t.Fatalf("typed nil open plus error returned %v", err)
	}
	dir.openErr = nil
	_, err = Apply(snapshot, 1024, 128, dir)
	if err != ErrNilFile {
		t.Fatalf("typed nil open without error returned %v", err)
	}
	if _, err := Apply(emptySnapshot(), 1024, 128, (*typedNilDirectory)(nil)); err != ErrNilDirectory {
		t.Fatalf("typed nil directory returned %v", err)
	}
}

func emptySnapshot() storageleveldbbootstrapassess.Snapshot {
	return storageleveldbbootstrapassess.Snapshot{Entries: []string{"LOCK"}}
}

func canonicalCurrent(t *testing.T) []byte {
	t.Helper()
	plan, err := storageleveldbbootstrapplan.Compose(1024, 128)
	if err != nil {
		t.Fatal(err)
	}
	return plan.Current
}

type memoryDirectory struct {
	files      map[string]*memoryFile
	step       int
	failAt     int
	failMethod string
	closeError error
}

func newMemoryDirectory(failAt int) *memoryDirectory {
	return &memoryDirectory{files: make(map[string]*memoryFile), failAt: failAt}
}

func (d *memoryDirectory) OpenExisting(name string) (File, error) {
	file := d.files[name]
	if file == nil {
		return nil, fs.ErrNotExist
	}
	file.closed = false
	return file, nil
}

func (d *memoryDirectory) CreateExclusive(name string, _ fs.FileMode) (File, error) {
	if _, exists := d.files[name]; exists {
		return nil, fs.ErrExist
	}
	file := &memoryFile{owner: d}
	d.files[name] = file
	if err := d.effect("create"); err != nil {
		return file, err
	}
	return file, nil
}

func (d *memoryDirectory) Sync() error { return d.effect("sync-dir") }

func (d *memoryDirectory) PublishNoReplace(source, destination string) error {
	if _, exists := d.files[destination]; exists {
		return fs.ErrExist
	}
	file, exists := d.files[source]
	if !exists {
		return fs.ErrNotExist
	}
	d.files[destination] = file
	delete(d.files, source)
	return d.effect("publish")
}

func (d *memoryDirectory) effect(method string) error {
	d.step++
	if d.failAt > 0 && d.step == d.failAt || d.failMethod == method {
		return errInjected
	}
	return nil
}

func (d *memoryDirectory) openFiles() int {
	count := 0
	for _, file := range d.files {
		if !file.closed {
			count++
		}
	}
	return count
}

func (d *memoryDirectory) snapshot() storageleveldbbootstrapassess.Snapshot {
	snapshot := emptySnapshot()
	for name, file := range d.files {
		data := bytes.Clone(file.data)
		observation := storageleveldbbootstrapassess.File{Present: true, Regular: true, Data: data}
		switch name {
		case storageleveldbbootstrapplan.CurrentName:
			snapshot.Current = observation
		case storageleveldbbootstrapplan.ManifestName:
			snapshot.Manifest = observation
		case storageleveldbbootstrapplan.WALName:
			snapshot.WAL = observation
		case "000001.dbtmp":
			snapshot.CurrentTmp = observation
		}
		snapshot.Entries = append(snapshot.Entries, name)
	}
	return snapshot
}

type memoryFile struct {
	owner  *memoryDirectory
	data   []byte
	closed bool
	closes int
}

func (f *memoryFile) ReadAt(dst []byte, offset int64) (int, error) {
	if f.closed {
		return 0, fs.ErrClosed
	}
	if offset >= int64(len(f.data)) {
		return 0, io.EOF
	}
	n := copy(dst, f.data[offset:])
	if n < len(dst) {
		return n, io.EOF
	}
	return n, nil
}

func (f *memoryFile) WriteAt(src []byte, offset int64) (int, error) {
	if f.closed {
		return 0, fs.ErrClosed
	}
	if offset < 0 {
		return 0, errors.New("negative offset")
	}
	end := int(offset) + len(src)
	if end > len(f.data) {
		f.data = append(f.data, make([]byte, end-len(f.data))...)
	}
	copy(f.data[offset:], src)
	if err := f.owner.effect("write"); err != nil {
		return len(src), err
	}
	return len(src), nil
}

func (f *memoryFile) Stat() (fs.FileInfo, error) {
	return memoryInfo{size: int64(len(f.data))}, nil
}

func (f *memoryFile) Sync() error {
	return f.owner.effect("sync-file")
}

func (f *memoryFile) Close() error {
	if !f.closed {
		f.closed = true
		f.closes++
	}
	if f.owner.closeError != nil {
		return f.owner.closeError
	}
	return f.owner.effect("close")
}

type memoryInfo struct{ size int64 }

func (i memoryInfo) Name() string       { return "memory" }
func (i memoryInfo) Size() int64        { return i.size }
func (i memoryInfo) Mode() fs.FileMode  { return 0644 }
func (i memoryInfo) ModTime() time.Time { return time.Time{} }
func (i memoryInfo) IsDir() bool        { return false }
func (i memoryInfo) Sys() any           { return nil }

type nilFile struct{}

func (*nilFile) ReadAt([]byte, int64) (int, error)  { panic("typed nil file was invoked") }
func (*nilFile) WriteAt([]byte, int64) (int, error) { panic("typed nil file was invoked") }
func (*nilFile) Stat() (fs.FileInfo, error)         { panic("typed nil file was invoked") }
func (*nilFile) Sync() error                        { panic("typed nil file was invoked") }
func (*nilFile) Close() error                       { panic("typed nil file was invoked") }

type typedNilDirectory struct {
	openErr      error
	openTypedNil bool
}

func (d typedNilDirectory) OpenExisting(string) (File, error) {
	if d.openTypedNil {
		var file *nilFile
		return file, d.openErr
	}
	return nil, d.openErr
}
func (d typedNilDirectory) CreateExclusive(string, fs.FileMode) (File, error) {
	var file *nilFile
	return file, d.openErr
}
func (typedNilDirectory) Sync() error                           { return nil }
func (typedNilDirectory) PublishNoReplace(string, string) error { return nil }
