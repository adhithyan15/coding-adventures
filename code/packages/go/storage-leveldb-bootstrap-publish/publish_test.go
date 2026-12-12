package storageleveldbbootstrappublish

import (
	"errors"
	"io/fs"
	"reflect"
	"strings"
	"testing"
	"time"

	storageexactwriteat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

type fakeInfo struct{ name string }

func (info fakeInfo) Name() string  { return info.name }
func (fakeInfo) Size() int64        { return 0 }
func (fakeInfo) Mode() fs.FileMode  { return 0600 }
func (fakeInfo) ModTime() time.Time { return time.Time{} }
func (fakeInfo) IsDir() bool        { return false }
func (fakeInfo) Sys() any           { return nil }

type fakeDirectory struct {
	existing           map[string]bool
	files              map[string]*fakeFile
	events             []string
	failAt             string
	failErr            error
	failures           map[string]error
	shortAt            string
	writeN             int
	afterPublishEffect bool
}

func newFakeDirectory() *fakeDirectory {
	return &fakeDirectory{existing: make(map[string]bool), files: make(map[string]*fakeFile)}
}

func (dir *fakeDirectory) record(event string) error {
	dir.events = append(dir.events, event)
	if err := dir.failures[event]; err != nil {
		return err
	}
	if dir.failAt == event {
		return dir.failErr
	}
	return nil
}

func (dir *fakeDirectory) Lstat(name string) (fs.FileInfo, error) {
	event := "check:" + name
	if err := dir.record(event); err != nil {
		return nil, err
	}
	if dir.existing[name] {
		return fakeInfo{name: name}, nil
	}
	return nil, fs.ErrNotExist
}

func (dir *fakeDirectory) CreateExclusive(name string, _ fs.FileMode) (File, error) {
	event := "create:" + name
	if err := dir.record(event); err != nil {
		return nil, err
	}
	if dir.existing[name] {
		return nil, fs.ErrExist
	}
	file := &fakeFile{dir: dir, name: name}
	dir.files[name] = file
	dir.existing[name] = true
	return file, nil
}

func (dir *fakeDirectory) PublishNoReplace(source, destination string) error {
	event := "publish:" + source + ":" + destination
	if err := dir.record(event); err != nil {
		if dir.afterPublishEffect {
			dir.existing[source] = false
			dir.existing[destination] = true
		}
		return err
	}
	if dir.existing[destination] {
		return fs.ErrExist
	}
	dir.existing[source] = false
	dir.existing[destination] = true
	return nil
}

func (dir *fakeDirectory) Sync() error {
	count := 0
	for _, event := range dir.events {
		if strings.HasPrefix(event, "dirsync:") {
			count++
		}
	}
	event := "dirsync:" + string(rune('0'+count+1))
	return dir.record(event)
}

type fakeFile struct {
	dir    *fakeDirectory
	name   string
	data   []byte
	closes int
}

func (file *fakeFile) WriteAt(source []byte, offset int64) (int, error) {
	event := "write:" + file.name
	if err := file.dir.record(event); err != nil {
		return 0, err
	}
	if file.dir.shortAt == event {
		return file.dir.writeN, nil
	}
	if offset != 0 {
		return 0, errors.New("unexpected nonzero write offset")
	}
	file.data = append([]byte(nil), source...)
	return len(source), nil
}

func (file *fakeFile) Sync() error { return file.dir.record("sync:" + file.name) }
func (file *fakeFile) Close() error {
	file.closes++
	return file.dir.record("close:" + file.name)
}

func TestPublishOrdersDurabilityBeforeAtomicCurrent(t *testing.T) {
	dir := newFakeDirectory()
	receipt, err := Publish(dir, 64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	wantEvents := []string{
		"check:CURRENT", "check:MANIFEST-000001", "check:000002.log", "check:000001.dbtmp",
		"create:MANIFEST-000001", "write:MANIFEST-000001", "sync:MANIFEST-000001", "close:MANIFEST-000001",
		"create:000002.log", "sync:000002.log", "close:000002.log", "dirsync:1",
		"create:000001.dbtmp", "write:000001.dbtmp", "sync:000001.dbtmp", "close:000001.dbtmp",
		"publish:000001.dbtmp:CURRENT", "dirsync:2",
	}
	if !reflect.DeepEqual(dir.events, wantEvents) {
		t.Fatalf("effects=%v, want %v", dir.events, wantEvents)
	}
	if receipt.Stage != StageComplete || receipt.FailureEffect != EffectNone || !receipt.CurrentMayBeVisible {
		t.Fatalf("receipt=%+v", receipt)
	}
	if !dir.existing["CURRENT"] || dir.existing[CurrentTempName] {
		t.Fatalf("namespace=%v", dir.existing)
	}
	if got := dir.files["MANIFEST-000001"].data; !reflect.DeepEqual(got, mustPlan(t).Manifest) {
		t.Fatal("manifest bytes differ from composed plan")
	}
	if log := dir.files["000002.log"]; log == nil || len(log.data) != 0 || log.closes != 1 {
		t.Fatalf("empty log=%+v", log)
	}
}

func TestReservedNamesRefuseBeforeAnyCreate(t *testing.T) {
	for _, name := range []string{"CURRENT", "MANIFEST-000001", "000002.log", CurrentTempName} {
		t.Run(name, func(t *testing.T) {
			dir := newFakeDirectory()
			dir.existing[name] = true
			receipt, err := Publish(dir, 64, 1024)
			if !errors.Is(err, ErrNameReserved) {
				t.Fatalf("error=%v", err)
			}
			var reserved *ReservedNameError
			if !errors.As(err, &reserved) || reserved.Name != name {
				t.Fatalf("reserved=%+v", reserved)
			}
			if receipt.Stage != StageNoEffects || receipt.FailureEffect != EffectCheckReservedName {
				t.Fatalf("receipt=%+v", receipt)
			}
			for _, event := range dir.events {
				if strings.HasPrefix(event, "create:") || strings.HasPrefix(event, "write:") || strings.HasPrefix(event, "sync:") || strings.HasPrefix(event, "dirsync:") || strings.HasPrefix(event, "publish:") {
					t.Fatalf("effect before full admission: %v", dir.events)
				}
			}
		})
	}
}

func TestFailureAtEveryBoundaryRetainsFirstErrorAndReceipt(t *testing.T) {
	failure := errors.New("injected boundary failure")
	for _, boundary := range []struct {
		event   string
		effect  Effect
		stage   Stage
		visible bool
	}{
		{"check:CURRENT", EffectCheckReservedName, StageNoEffects, false},
		{"create:MANIFEST-000001", EffectCreateManifest, StageNoEffects, false},
		{"write:MANIFEST-000001", EffectWriteManifest, StageManifestCreated, false},
		{"sync:MANIFEST-000001", EffectSyncManifest, StageManifestWritten, false},
		{"close:MANIFEST-000001", EffectCloseManifest, StageManifestSynced, false},
		{"create:000002.log", EffectCreateWAL, StageManifestClosed, false},
		{"sync:000002.log", EffectSyncWAL, StageWALCreated, false},
		{"close:000002.log", EffectCloseWAL, StageWALSynced, false},
		{"dirsync:1", EffectSyncInitialNamespace, StageWALClosed, false},
		{"create:000001.dbtmp", EffectCreateCurrentTemp, StageInitialNamespaceSynced, false},
		{"write:000001.dbtmp", EffectWriteCurrent, StageCurrentTempCreated, false},
		{"sync:000001.dbtmp", EffectSyncCurrent, StageCurrentWritten, false},
		{"close:000001.dbtmp", EffectCloseCurrent, StageCurrentSynced, false},
		{"publish:000001.dbtmp:CURRENT", EffectPublishCurrent, StageCurrentClosed, true},
		{"dirsync:2", EffectSyncPublishedNamespace, StageCurrentPublished, true},
	} {
		t.Run(boundary.event, func(t *testing.T) {
			dir := newFakeDirectory()
			dir.failAt, dir.failErr = boundary.event, failure
			receipt, err := Publish(dir, 64, 1024)
			if err != failure {
				t.Fatalf("error=%v, want exact injected error", err)
			}
			if receipt.FailureEffect != boundary.effect || receipt.Stage != boundary.stage || receipt.CurrentMayBeVisible != boundary.visible {
				t.Fatalf("receipt=%+v", receipt)
			}
			failureIndex := -1
			for index, event := range dir.events {
				if event == boundary.event {
					failureIndex = index
					break
				}
			}
			if failureIndex < 0 {
				t.Fatalf("missing failed boundary event %q in %v", boundary.event, dir.events)
			}
			for _, event := range dir.events[failureIndex+1:] {
				if !strings.HasPrefix(event, "close:") {
					t.Fatalf("operation continued after first failure: %v", dir.events)
				}
			}
			for _, file := range dir.files {
				if file.closes != 1 {
					t.Fatalf("created file %s closed %d times", file.name, file.closes)
				}
			}
		})
	}
}

func TestFirstWriteErrorSurvivesCloseError(t *testing.T) {
	writeErr, closeErr := errors.New("write refusal"), errors.New("close refusal")
	dir := newFakeDirectory()
	dir.failAt, dir.failErr = "write:MANIFEST-000001", writeErr
	dir.failures = map[string]error{"close:MANIFEST-000001": closeErr}
	receipt, err := Publish(dir, 64, 1024)
	if err != writeErr || receipt.FailureEffect != EffectWriteManifest {
		t.Fatalf("first error=%v receipt=%+v", err, receipt)
	}
	if file := dir.files["MANIFEST-000001"]; file == nil || file.closes != 1 {
		t.Fatalf("manifest not closed after write refusal: %+v", file)
	}

}

func TestShortWriteIsExact(t *testing.T) {
	dir := newFakeDirectory()
	dir.shortAt, dir.writeN = "write:MANIFEST-000001", 1
	receipt, err := Publish(dir, 64, 1024)
	if err != storageexactwriteat.ErrShortWrite || receipt.FailureEffect != EffectWriteManifest {
		t.Fatalf("short write error=%v receipt=%+v", err, receipt)
	}
	if file := dir.files["MANIFEST-000001"]; file == nil || file.closes != 1 {
		t.Fatalf("manifest file not closed exactly once: %+v", file)
	}
}

func TestPublishErrorMayFollowAtomicRename(t *testing.T) {
	failure := errors.New("rename acknowledgement lost")
	dir := newFakeDirectory()
	dir.failAt, dir.failErr, dir.afterPublishEffect = "publish:000001.dbtmp:CURRENT", failure, true
	receipt, err := Publish(dir, 64, 1024)
	if err != failure || receipt.FailureEffect != EffectPublishCurrent || !receipt.CurrentMayBeVisible || receipt.Stage != StageCurrentClosed {
		t.Fatalf("receipt/error=%+v/%v", receipt, err)
	}
	if !dir.existing["CURRENT"] || dir.existing[CurrentTempName] {
		t.Fatalf("fake rename effect not modeled: %v", dir.existing)
	}
}

func TestNilDirectoryAndComposeRefusalHaveNoEffects(t *testing.T) {
	if _, err := Publish(nil, 64, 1024); err != ErrNilDirectory {
		t.Fatalf("nil directory error=%v", err)
	}
	dir := newFakeDirectory()
	receipt, err := Publish(dir, -1, 1024)
	_, wantErr := storageleveldbversionedit.Encode(storageleveldbversionedit.Edit{}, -1, 1024)
	if err != wantErr || receipt != (Receipt{}) {
		t.Fatalf("receipt/error=%+v/%v, want zero receipt and %v", receipt, err, wantErr)
	}
	if len(dir.events) != 0 {
		t.Fatalf("effects on compose refusal: %v", dir.events)
	}
}

func FuzzPublishLimitPrecedenceAndEffectReceipt(f *testing.F) {
	for boundary := uint8(0); boundary < 15; boundary++ {
		f.Add(64, uint8(255), boundary, false)
	}
	f.Add(-1, uint8(0), uint8(14), false)
	f.Add(0, uint8(255), uint8(4), false)
	f.Add(64, uint8(255), uint8(2), true)
	f.Fuzz(func(t *testing.T, recordLimit int, fieldLimit uint8, boundaryIndex uint8, shortWrite bool) {
		if recordLimit < -1 || recordLimit > 4096 {
			return
		}
		limits := []struct {
			event   string
			effect  Effect
			stage   Stage
			visible bool
		}{
			{"check:CURRENT", EffectCheckReservedName, StageNoEffects, false},
			{"create:MANIFEST-000001", EffectCreateManifest, StageNoEffects, false},
			{"write:MANIFEST-000001", EffectWriteManifest, StageManifestCreated, false},
			{"sync:MANIFEST-000001", EffectSyncManifest, StageManifestWritten, false},
			{"close:MANIFEST-000001", EffectCloseManifest, StageManifestSynced, false},
			{"create:000002.log", EffectCreateWAL, StageManifestClosed, false},
			{"sync:000002.log", EffectSyncWAL, StageWALCreated, false},
			{"close:000002.log", EffectCloseWAL, StageWALSynced, false},
			{"dirsync:1", EffectSyncInitialNamespace, StageWALClosed, false},
			{"create:000001.dbtmp", EffectCreateCurrentTemp, StageInitialNamespaceSynced, false},
			{"write:000001.dbtmp", EffectWriteCurrent, StageCurrentTempCreated, false},
			{"sync:000001.dbtmp", EffectSyncCurrent, StageCurrentWritten, false},
			{"close:000001.dbtmp", EffectCloseCurrent, StageCurrentSynced, false},
			{"publish:000001.dbtmp:CURRENT", EffectPublishCurrent, StageCurrentClosed, true},
			{"dirsync:2", EffectSyncPublishedNamespace, StageCurrentPublished, true},
		}
		maxRecord, maxField := recordLimit, uint32(fieldLimit)
		dir := newFakeDirectory()
		_, lowerErr := storageleveldbbootstrapplan.Compose(maxRecord, maxField)
		if lowerErr != nil {
			receipt, err := Publish(dir, maxRecord, maxField)
			if err != lowerErr || receipt != (Receipt{}) || len(dir.events) != 0 {
				t.Fatalf("limits %d/%d refusal receipt/error=%+v/%v lower=%v events=%v", maxRecord, maxField, receipt, err, lowerErr, dir.events)
			}
			return
		}
		boundary := limits[int(boundaryIndex)%len(limits)]
		failure := errors.New("fuzzed boundary error")
		if shortWrite && strings.HasPrefix(boundary.event, "write:") {
			dir.shortAt, dir.writeN = boundary.event, 1
		} else {
			dir.failAt, dir.failErr = boundary.event, failure
		}
		receipt, err := Publish(dir, maxRecord, maxField)
		wantErr := error(failure)
		if dir.shortAt != "" {
			wantErr = storageexactwriteat.ErrShortWrite
		}
		if err != wantErr || receipt.FailureEffect != boundary.effect || receipt.Stage != boundary.stage || receipt.CurrentMayBeVisible != boundary.visible {
			t.Fatalf("limits %d/%d boundary %q receipt/error=%+v/%v", maxRecord, maxField, boundary.event, receipt, err)
		}
		index := -1
		for i, event := range dir.events {
			if event == boundary.event {
				index = i
				break
			}
		}
		if index < 0 {
			t.Fatalf("boundary %q absent from %v", boundary.event, dir.events)
		}
		for _, event := range dir.events[index+1:] {
			if !strings.HasPrefix(event, "close:") {
				t.Fatalf("effects continued after %q: %v", boundary.event, dir.events)
			}
		}
	})
}

func mustPlan(t *testing.T) storageleveldbbootstrapplan.Plan {
	t.Helper()
	plan, err := storageleveldbbootstrapplan.Compose(64, 1024)
	if err != nil {
		t.Fatal(err)
	}
	return plan
}
