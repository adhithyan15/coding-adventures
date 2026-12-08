package storageleveldbheldversionrecovery

import (
	"bytes"
	"errors"
	"io"
	"io/fs"
	"reflect"
	"sync"
	"testing"
	"time"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldbcurrentpointer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogreadblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block"
	storageleveldblogreassembly "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly"
	storageleveldbmanifestopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-open"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversioneditentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry"
	storageleveldbversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-recovery"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
)

const manifestNumber = 7

func TestRecoverBindsExactHeldPointerAndSnapshot(t *testing.T) {
	first := completeRecord("cmp")
	first.NewFiles = []storageleveldbversionedit.NewFile{newFile(0, 12, "a", "z", 120)}
	first.CompactPointers = []storageleveldbversionedit.CompactPointer{{
		Level: 4, Key: internal("old", 5, storageleveldbinternalkey.Value),
	}}
	second := storageleveldbversionedit.Edit{
		LastSequence: optional(900),
		CompactPointers: []storageleveldbversionedit.CompactPointer{{
			Level: 4, Key: internal("new", 6, storageleveldbinternalkey.Deletion),
		}},
	}
	image := manifestImage(t, first, second)
	directory, manifestFile := newDirectory(t, image)
	manifest, err := storageleveldbmanifestopen.Open(directory)
	if err != nil {
		t.Fatal(err)
	}
	selectedPointer := manifest.Pointer()
	selectedSize := manifest.Size()

	// Changes to the path selection after Open do not retarget the held view.
	otherImage := manifestImage(t, completeRecord("other"))
	replacement := newTestFile(selectedPointer.Name, otherImage)
	directory.files[selectedPointer.Name] = replacement
	otherPointer, err := storageleveldbcurrentpointer.Encode(manifestNumber + 1)
	if err != nil {
		t.Fatal(err)
	}
	directory.files["CURRENT"].data = otherPointer

	got, err := Recover(manifest, "cmp", standardLimits())
	if err != nil {
		t.Fatal(err)
	}
	if got.Pointer != selectedPointer || got.Pointer.Name == "" {
		t.Fatalf("recovered held pointer = %#v, want %#v", got.Pointer, selectedPointer)
	}
	if selectedSize != int64(len(image)) || manifestFile.readCount == 0 || replacement.readCount != 0 {
		t.Fatalf("held extent/read selection size=%d old reads=%d replacement reads=%d", selectedSize, manifestFile.readCount, replacement.readCount)
	}
	wantCounters := storageleveldbversionscalars.Counters{NextFileNumber: 100, LogNumber: 4, LastSequence: 900}
	if got.Snapshot.Counters != wantCounters {
		t.Fatalf("counters = %#v, want %#v", got.Snapshot.Counters, wantCounters)
	}
	file, ok := got.Snapshot.Files.Find(12)
	if !ok {
		t.Fatal("recovered file missing")
	}
	if metadata, _ := file.Metadata(); metadata.Level != 0 || metadata.FileSize != 120 {
		t.Fatalf("file metadata = %#v", metadata)
	}
	if key, ok := got.Snapshot.CompactionPointers.At(4); !ok || !bytes.Equal(key, internal("new", 6, storageleveldbinternalkey.Deletion)) {
		t.Fatalf("pointer = %x, %v", key, ok)
	}
	if manifestFile.closeCount != 0 {
		t.Fatal("Recover closed caller-owned manifest")
	}
	if count, readErr := manifest.ReadAt(make([]byte, 1), 0); count != 1 || readErr != nil {
		t.Fatalf("held manifest unavailable after recovery: %d, %v", count, readErr)
	}
	if err := manifest.Close(); err != nil || manifestFile.closeCount != 1 {
		t.Fatalf("caller Close = %v, close count %d", err, manifestFile.closeCount)
	}
}

func TestRecoverViewReturnsFinalSnapshotAndExactPhysicalEnd(t *testing.T) {
	first := completeRecord("cmp")
	first.NewFiles = []storageleveldbversionedit.NewFile{newFile(0, 12, "a", "z", 120)}
	second := storageleveldbversionedit.Edit{LastSequence: optional(900)}
	image := manifestImage(t, first, second)
	snapshot, end, err := RecoverView(bytes.NewReader(image), int64(len(image)), "cmp", standardLimits())
	if err != nil {
		t.Fatal(err)
	}
	if end != int64(len(image)) {
		t.Fatalf("physical end=%d, want %d", end, len(image))
	}
	if snapshot.Counters != (storageleveldbversionscalars.Counters{NextFileNumber: 100, LogNumber: 4, LastSequence: 900}) {
		t.Fatalf("snapshot counters=%#v", snapshot.Counters)
	}
	if file, ok := snapshot.Files.Find(12); !ok {
		t.Fatal("snapshot lacks NewFile from earlier edit")
	} else if metadata, _ := file.Metadata(); metadata.Level != 0 || metadata.FileSize != 120 {
		t.Fatalf("snapshot metadata=%#v", metadata)
	}
}

func TestRecoverViewUsesLastAdmittedEndForTornTail(t *testing.T) {
	valid := manifestImage(t, completeRecord("cmp"))
	partial, err := storageleveldblogfragment.Encode(int64(len(valid)), storageleveldblogfragment.First, []byte("torn manifest suffix"))
	if err != nil {
		t.Fatal(err)
	}
	image := append(append([]byte(nil), valid...), partial...)
	snapshot, end, err := RecoverView(bytes.NewReader(image), int64(len(image)), "cmp", standardLimits())
	if err != nil || end != int64(len(valid)) || snapshot.Counters.LastSequence != 77 {
		t.Fatalf("torn recovery=(%#v,%d,%v), safe prefix end=%d", snapshot, end, err, len(valid))
	}
}

func TestRecoverViewRefusalsReturnNoPartialSnapshotOrEnd(t *testing.T) {
	overlapFirst := completeRecord("cmp")
	overlapFirst.NewFiles = []storageleveldbversionedit.NewFile{newFile(2, 1, "a", "z", 10)}
	overlapSecond := storageleveldbversionedit.Edit{NewFiles: []storageleveldbversionedit.NewFile{newFile(2, 2, "m", "q", 20)}}
	changedAfterValid := append(append([]byte(nil), manifestImage(t, completeRecord("cmp"))...), rawFrame(t, int64(len(manifestImage(t, completeRecord("cmp")))), []byte{0x7f})...)
	for _, test := range []struct {
		name       string
		image      []byte
		comparator string
		want       error
	}{
		{"comparator mismatch", manifestImage(t, completeRecord("other")), "cmp", storageleveldbversionscalars.ErrComparatorMismatch},
		{"missing counters", manifestImage(t, storageleveldbversionedit.Edit{Comparator: storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("cmp")}}), "cmp", storageleveldbversionscalars.ErrMissingNextFileNumber},
		{"version overlap", manifestImage(t, overlapFirst, overlapSecond), "cmp", storageleveldblevelfiles.ErrOverlappingFiles},
		{"invalid edit after valid prefix", changedAfterValid, "cmp", storageleveldbversioneditentry.ErrUnknownTag},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, end, err := RecoverView(bytes.NewReader(test.image), int64(len(test.image)), test.comparator, standardLimits())
			if err != test.want || !reflect.DeepEqual(got, storageleveldbversionrecovery.Snapshot{}) || end != 0 {
				t.Fatalf("RecoverView refusal=(%#v,%d,%v), want zero output and %v", got, end, err, test.want)
			}
		})
	}
}

func TestRecoverViewPreservesConstructorAndSourceErrors(t *testing.T) {
	if got, end, err := RecoverView(nil, -1, "cmp", standardLimits()); err != storageexactreadat.ErrNilReader || !reflect.DeepEqual(got, storageleveldbversionrecovery.Snapshot{}) || end != 0 {
		t.Fatalf("nil source precedence=(%#v,%d,%v)", got, end, err)
	}
	if got, end, err := RecoverView(bytes.NewReader(nil), -1, "cmp", standardLimits()); err != storageleveldblogreadblock.ErrNegativeFileSize || !reflect.DeepEqual(got, storageleveldbversionrecovery.Snapshot{}) || end != 0 {
		t.Fatalf("negative size=(%#v,%d,%v)", got, end, err)
	}
	deviceError := errors.New("held view read failure")
	image := manifestImage(t, completeRecord("cmp"))
	source := &testFile{name: "held-manifest", data: image, readErr: deviceError}
	if got, end, err := RecoverView(source, int64(len(image)), "cmp", standardLimits()); err != deviceError || !reflect.DeepEqual(got, storageleveldbversionrecovery.Snapshot{}) || end != 0 {
		t.Fatalf("source error=(%#v,%d,%v)", got, end, err)
	}
}

func TestRecoverViewFinishFailureReturnsNoEnd(t *testing.T) {
	image := manifestImage(t, storageleveldbversionedit.Edit{Comparator: storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("cmp")}})
	got, end, err := RecoverView(bytes.NewReader(image), int64(len(image)), "cmp", standardLimits())
	if err != storageleveldbversionscalars.ErrMissingNextFileNumber || !reflect.DeepEqual(got, storageleveldbversionrecovery.Snapshot{}) || end != 0 {
		t.Fatalf("finish failure=(%#v,%d,%v), want zero snapshot/end", got, end, err)
	}
}

func TestNoManifestAndConstructorRefusalPrecedence(t *testing.T) {
	for _, manifest := range []*storageleveldbmanifestopen.Manifest{nil, {}} {
		if got, err := Recover(manifest, "cmp", Limits{MaxRecordBytes: -1, MaxEntries: -1}); err != ErrNoManifest || !reflect.DeepEqual(got, Recovered{}) {
			t.Fatalf("unconfigured manifest = %#v, %v", got, err)
		}
	}
	directory, file := newDirectory(t, manifestImage(t, completeRecord("cmp")))
	manifest, err := storageleveldbmanifestopen.Open(directory)
	if err != nil {
		t.Fatal(err)
	}
	for _, test := range []struct {
		limits Limits
		want   error
	}{
		{Limits{MaxRecordBytes: -1, MaxEntries: 4, MaxFieldBytes: 100}, storageleveldblogreassembly.ErrNegativeLimit},
		{Limits{MaxRecordBytes: 100, MaxEntries: -1, MaxFieldBytes: 100}, storageleveldbversionedit.ErrInvalidEntryLimit},
	} {
		got, err := Recover(manifest, "cmp", test.limits)
		if err != test.want || !reflect.DeepEqual(got, Recovered{}) {
			t.Fatalf("constructor refusal = %#v, %v; want %v", got, err, test.want)
		}
		if file.readCount != 0 {
			t.Fatalf("constructor refusal read manifest %d times", file.readCount)
		}
	}
}

func TestEarlyRefusingEditStopsBeforeLaterPhysicalBlockAndKeepsOwnership(t *testing.T) {
	image := make([]byte, storageleveldblogfragment.BlockBytes*2)
	first := fullFrame(t, 0, completeRecord("cmp"))
	secondEdit := storageleveldbversionedit.Edit{
		Comparator: storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("wrong")},
	}
	second := fullFrame(t, int64(len(first)), secondEdit)
	copy(image, first)
	copy(image[len(first):], second)
	last := fullFrame(t, 0, storageleveldbversionedit.Edit{LastSequence: optional(1234)})
	copy(image[storageleveldblogfragment.BlockBytes:], last)
	directory, file := newDirectory(t, image)
	manifest, err := storageleveldbmanifestopen.Open(directory)
	if err != nil {
		t.Fatal(err)
	}

	got, err := Recover(manifest, "cmp", standardLimits())
	if err != storageleveldbversionscalars.ErrComparatorMismatch || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("refusing record = %#v, %v", got, err)
	}
	file.mu.Lock()
	readOffsets := append([]int64(nil), file.readOffsets...)
	closeCount := file.closeCount
	file.mu.Unlock()
	for _, offset := range readOffsets {
		if offset >= storageleveldblogfragment.BlockBytes {
			t.Fatalf("read continued after refusing record: offsets %#v", readOffsets)
		}
	}
	if closeCount != 0 {
		t.Fatal("refusal closed caller-owned manifest")
	}
	if count, readErr := manifest.ReadAt(make([]byte, 1), 0); count != 1 || readErr != nil {
		t.Fatalf("manifest not available for caller cleanup after refusal: %d, %v", count, readErr)
	}
	if err := manifest.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestTerminalAndTornManifestBehavior(t *testing.T) {
	missingRequired := storageleveldbversionedit.Edit{Comparator: storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("cmp")}}
	directory, file := newDirectory(t, manifestImage(t, missingRequired))
	manifest, err := storageleveldbmanifestopen.Open(directory)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Recover(manifest, "cmp", standardLimits())
	if err != storageleveldbversionscalars.ErrMissingNextFileNumber || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("terminal scalar refusal = %#v, %v", got, err)
	}
	if file.closeCount != 0 {
		t.Fatal("terminal refusal closed manifest")
	}

	image := manifestImage(t, completeRecord("cmp"))
	payload, err := storageleveldbversionedit.Encode(storageleveldbversionedit.Edit{
		LastSequence: optional(999),
	}, 256, 4096)
	if err != nil {
		t.Fatal(err)
	}
	torn, err := storageleveldblogfragment.Encode(int64(len(image)), storageleveldblogfragment.First, payload)
	if err != nil {
		t.Fatal(err)
	}
	image = append(image, torn...)
	directory, _ = newDirectory(t, image)
	manifest, err = storageleveldbmanifestopen.Open(directory)
	if err != nil {
		t.Fatal(err)
	}
	got, err = Recover(manifest, "cmp", standardLimits())
	if err != nil || got.Pointer.Name == "" || got.Snapshot.Counters.LastSequence != 77 {
		t.Fatalf("torn final record recovery = %#v, %v", got, err)
	}
}

func TestReadFaultAndRecordLimitPreserveZeroOutputAndCallerOwnership(t *testing.T) {
	deviceFault := errors.New("manifest read fault")
	directory, file := newDirectory(t, manifestImage(t, completeRecord("cmp")))
	manifest, err := storageleveldbmanifestopen.Open(directory)
	if err != nil {
		t.Fatal(err)
	}
	file.mu.Lock()
	file.readErr = deviceFault
	file.mu.Unlock()
	if got, err := Recover(manifest, "cmp", standardLimits()); err != deviceFault || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("source read refusal = %#v, %v", got, err)
	}
	file.mu.Lock()
	reads, closeCount := file.readCount, file.closeCount
	file.readErr = nil
	file.mu.Unlock()
	if reads != 1 || closeCount != 0 {
		t.Fatalf("read fault effects = reads %d, closes %d", reads, closeCount)
	}
	if count, err := manifest.ReadAt(make([]byte, 1), 0); count != 1 || err != nil {
		t.Fatalf("failed recovery consumed held descriptor: %d, %v", count, err)
	}
	if err := manifest.Close(); err != nil || file.closeCount != 1 {
		t.Fatalf("caller Close after read refusal = %v, close count %d", err, file.closeCount)
	}

	directory, file = newDirectory(t, manifestImage(t, completeRecord("cmp")))
	manifest, err = storageleveldbmanifestopen.Open(directory)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Recover(manifest, "cmp", Limits{MaxRecordBytes: 4096, MaxEntries: 0, MaxFieldBytes: 4096})
	if err != storageleveldbversionedit.ErrTooManyEntries || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("record entry limit = %#v, %v", got, err)
	}
	if file.readCount != 1 {
		t.Fatalf("entry cap read count = %d, want one selected block", file.readCount)
	}
}

func TestOverlapIntroducedByOneRecordIsRefusedAtThatRecord(t *testing.T) {
	first := completeRecord("cmp")
	first.NewFiles = []storageleveldbversionedit.NewFile{newFile(2, 1, "a", "z", 10)}
	second := storageleveldbversionedit.Edit{
		NewFiles: []storageleveldbversionedit.NewFile{newFile(2, 2, "m", "q", 20)},
	}
	directory, _ := newDirectory(t, manifestImage(t, first, second))
	manifest, err := storageleveldbmanifestopen.Open(directory)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Recover(manifest, "cmp", standardLimits())
	if err != storageleveldblevelfiles.ErrOverlappingFiles || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("overlap refusal = %#v, %v", got, err)
	}
}

func TestRepeatedAndConcurrentRecoveriesAreIndependent(t *testing.T) {
	edit := completeRecord("cmp")
	edit.CompactPointers = []storageleveldbversionedit.CompactPointer{{Level: 5, Key: internal("stable", 10, storageleveldbinternalkey.Value)}}
	directory, file := newDirectory(t, manifestImage(t, edit))
	manifest, err := storageleveldbmanifestopen.Open(directory)
	if err != nil {
		t.Fatal(err)
	}
	wantPointer := manifest.Pointer()
	const workers = 8
	var wait sync.WaitGroup
	for worker := 0; worker < workers; worker++ {
		wait.Add(1)
		go func() {
			defer wait.Done()
			for iteration := 0; iteration < 4; iteration++ {
				got, err := Recover(manifest, "cmp", standardLimits())
				if err != nil || got.Pointer != wantPointer || got.Snapshot.Counters.LastSequence != 77 {
					t.Errorf("parallel Recover = %#v, %v", got, err)
					return
				}
				key, ok := got.Snapshot.CompactionPointers.At(5)
				if !ok || !bytes.Equal(key, internal("stable", 10, storageleveldbinternalkey.Value)) {
					t.Errorf("parallel pointer = %x, %v", key, ok)
					return
				}
			}
		}()
	}
	wait.Wait()
	if file.closeCount != 0 {
		t.Fatal("Recover closed shared manifest")
	}
}

func FuzzRecoverHeldManifest(f *testing.F) {
	for _, seed := range [][]byte{{}, {1}, {0xff, 0, 0, 0}, bytes.Repeat([]byte{0}, 20)} {
		f.Add(seed, int32(1024), int32(8), uint32(128))
	}
	f.Fuzz(func(t *testing.T, data []byte, maxRecordBytes, maxEntries int32, maxFieldBytes uint32) {
		if len(data) > 4096 || maxRecordBytes < 0 || maxRecordBytes > 4096 || maxEntries < 0 || maxEntries > 64 || maxFieldBytes > 4096 {
			t.Skip()
		}
		image := rawFrame(t, 0, data)
		directory, _ := newDirectory(t, image)
		manifest, err := storageleveldbmanifestopen.Open(directory)
		if err != nil {
			t.Fatal(err)
		}
		before := bytes.Clone(data)
		got, err := Recover(manifest, "cmp", Limits{MaxRecordBytes: int(maxRecordBytes), MaxEntries: int(maxEntries), MaxFieldBytes: maxFieldBytes})
		if !bytes.Equal(data, before) {
			t.Fatal("Recover changed fuzz input")
		}
		if err != nil && !reflect.DeepEqual(got, Recovered{}) {
			t.Fatalf("refusal leaked recovered state: %#v, %v", got, err)
		}
	})
}

type testFS struct {
	files map[string]*testFile
}

func (directory *testFS) Open(name string) (fs.File, error) {
	file, ok := directory.files[name]
	if !ok {
		return nil, fs.ErrNotExist
	}
	return file, nil
}

type testFile struct {
	mu          sync.Mutex
	name        string
	data        []byte
	readOffsets []int64
	readCount   int
	readErr     error
	closeCount  int
}

func (file *testFile) Stat() (fs.FileInfo, error) {
	return testFileInfo{name: file.name, size: int64(len(file.data))}, nil
}

func (file *testFile) Read([]byte) (int, error) { return 0, io.EOF }

func (file *testFile) ReadAt(destination []byte, offset int64) (int, error) {
	file.mu.Lock()
	file.readOffsets = append(file.readOffsets, offset)
	file.readCount++
	data := bytes.Clone(file.data)
	readErr := file.readErr
	file.mu.Unlock()
	if readErr != nil {
		return 0, readErr
	}
	return bytes.NewReader(data).ReadAt(destination, offset)
}

func (file *testFile) Close() error {
	file.mu.Lock()
	file.closeCount++
	file.mu.Unlock()
	return nil
}

type testFileInfo struct {
	name string
	size int64
}

func (info testFileInfo) Name() string       { return info.name }
func (info testFileInfo) Size() int64        { return info.size }
func (info testFileInfo) Mode() fs.FileMode  { return 0o600 }
func (info testFileInfo) ModTime() time.Time { return time.Time{} }
func (info testFileInfo) IsDir() bool        { return false }
func (info testFileInfo) Sys() any           { return nil }

func newDirectory(t *testing.T, manifest []byte) (*testFS, *testFile) {
	t.Helper()
	current, err := storageleveldbcurrentpointer.Encode(manifestNumber)
	if err != nil {
		t.Fatal(err)
	}
	pointer, err := storageleveldbcurrentpointer.Decode(current)
	if err != nil {
		t.Fatal(err)
	}
	currentFile := &testFile{name: "CURRENT", data: current}
	manifestFile := &testFile{name: pointer.Name, data: bytes.Clone(manifest)}
	return &testFS{files: map[string]*testFile{
		"CURRENT": currentFile, pointer.Name: manifestFile,
	}}, manifestFile
}

func newTestFile(name string, data []byte) *testFile {
	return &testFile{name: name, data: bytes.Clone(data)}
}

func standardLimits() Limits {
	return Limits{MaxRecordBytes: 4096, MaxEntries: 128, MaxFieldBytes: 4096}
}

func completeRecord(comparator string) storageleveldbversionedit.Edit {
	return storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte(comparator)},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 100},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 4},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 77},
	}
}

func optional(value uint64) storageleveldbversionedit.OptionalNumber {
	return storageleveldbversionedit.OptionalNumber{Present: true, Value: value}
}

func newFile(level uint32, number uint64, smallest, largest string, size uint64) storageleveldbversionedit.NewFile {
	return storageleveldbversionedit.NewFile{
		Level: level, Number: number, FileSize: size,
		Smallest: internal(smallest, 5, storageleveldbinternalkey.Value),
		Largest:  internal(largest, 1, storageleveldbinternalkey.Value),
	}
}

func internal(user string, sequence uint64, kind storageleveldbinternalkey.Kind) []byte {
	wire, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte(user), Sequence: sequence, Kind: kind})
	if err != nil {
		panic(err)
	}
	return wire
}

func manifestImage(t *testing.T, edits ...storageleveldbversionedit.Edit) []byte {
	t.Helper()
	var image []byte
	for _, edit := range edits {
		payload, err := storageleveldbversionedit.Encode(edit, 256, 4096)
		if err != nil {
			t.Fatal(err)
		}
		frame, err := storageleveldblogfragment.Encode(int64(len(image)), storageleveldblogfragment.Full, payload)
		if err != nil {
			t.Fatal(err)
		}
		image = append(image, frame...)
	}
	return image
}

func fullFrame(t *testing.T, offset int64, edit storageleveldbversionedit.Edit) []byte {
	t.Helper()
	payload, err := storageleveldbversionedit.Encode(edit, 256, 4096)
	if err != nil {
		t.Fatal(err)
	}
	return rawFrame(t, offset, payload)
}

func rawFrame(t *testing.T, offset int64, payload []byte) []byte {
	t.Helper()
	frame, err := storageleveldblogfragment.Encode(offset, storageleveldblogfragment.Full, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}
