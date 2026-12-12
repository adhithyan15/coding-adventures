package storageleveldblivetableset

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"reflect"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbliveopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-open"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
	storageleveldbpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
	storagessttableindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index"
)

type testFS struct {
	mu        sync.Mutex
	files     map[string]*testFile
	openFn    func(string) (fs.File, error)
	opens     []string
	panicName string
}

func (directory *testFS) Open(name string) (fs.File, error) {
	directory.mu.Lock()
	directory.opens = append(directory.opens, name)
	panicName := directory.panicName
	openFn := directory.openFn
	file := directory.files[name]
	directory.mu.Unlock()
	if name == panicName {
		panic("admission panic")
	}
	if openFn != nil {
		return openFn(name)
	}
	if file == nil {
		return nil, fs.ErrNotExist
	}
	return file, nil
}

type testFile struct {
	mu         sync.Mutex
	name       string
	data       []byte
	reads      int
	closes     int
	closeErr   error
	readErr    error
	entered    chan struct{}
	release    chan struct{}
	blockNext  bool
	closeOrder *[]string
}

func (file *testFile) Stat() (fs.FileInfo, error) {
	return testInfo{name: file.name, size: int64(len(file.data))}, nil
}
func (file *testFile) Read([]byte) (int, error) { return 0, io.EOF }
func (file *testFile) ReadAt(dst []byte, offset int64) (int, error) {
	file.mu.Lock()
	file.reads++
	err := file.readErr
	entered, release := file.entered, file.release
	block := file.blockNext && entered != nil
	if block {
		file.blockNext = false
	}
	file.mu.Unlock()
	if block {
		close(entered)
		<-release
	}
	if err != nil {
		return 0, err
	}
	if offset < 0 || offset > int64(len(file.data)) || int64(len(dst)) > int64(len(file.data))-offset {
		return 0, io.EOF
	}
	return copy(dst, file.data[offset:offset+int64(len(dst))]), nil
}
func (file *testFile) Close() error {
	file.mu.Lock()
	defer file.mu.Unlock()
	file.closes++
	if file.closeOrder != nil {
		*file.closeOrder = append(*file.closeOrder, file.name)
	}
	return file.closeErr
}

type testInfo struct {
	name string
	size int64
}

func (info testInfo) Name() string  { return info.name }
func (info testInfo) Size() int64   { return info.size }
func (testInfo) Mode() fs.FileMode  { return 0o600 }
func (testInfo) ModTime() time.Time { return time.Time{} }
func (testInfo) IsDir() bool        { return false }
func (testInfo) Sys() any           { return nil }

func tableBytes(t *testing.T, user, value string) []byte {
	t.Helper()
	key := append([]byte(user), make([]byte, 8)...)
	binary.LittleEndian.PutUint64(key[len(key)-8:], 1<<8|uint64(storageleveldbinternalkey.Value))
	payload, err := storagesstrestartblock.Encode([]storagesstrestartblock.Entry{{Key: key, Value: []byte(value)}}, 1)
	if err != nil {
		t.Fatal(err)
	}
	dataFrame, err := storagesstblocktrailer.Encode(payload)
	if err != nil {
		t.Fatal(err)
	}
	metaPayload, err := storagesstrestartblock.Encode(nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	metaFrame, err := storagesstblocktrailer.Encode(metaPayload)
	if err != nil {
		t.Fatal(err)
	}
	indexPayload, err := storagessttableindex.Encode([]storagessttableindex.Entry{{Key: key, Handle: storagesstblockhandle.Handle{Offset: 0, Size: uint64(len(payload))}}})
	if err != nil {
		t.Fatal(err)
	}
	indexFrame, err := storagesstblocktrailer.Encode(indexPayload)
	if err != nil {
		t.Fatal(err)
	}
	indexOffset := uint64(len(dataFrame) + len(metaFrame))
	metaOffset := uint64(len(dataFrame))
	footer, err := storagessttablefooter.Encode(storagessttablefooter.Footer{
		Metaindex: storagesstblockhandle.Handle{Offset: metaOffset, Size: uint64(len(metaPayload))},
		Index:     storagesstblockhandle.Handle{Offset: indexOffset, Size: uint64(len(indexPayload))},
	})
	if err != nil {
		t.Fatal(err)
	}
	return append(append(append(dataFrame, metaFrame...), indexFrame...), footer...)
}

func binding(number uint64, name string, data []byte) storageleveldbtablecatalog.Table {
	return storageleveldbtablecatalog.Table{Number: number, Name: name, DeclaredSize: uint64(len(data))}
}

func TestOpenAndLookupUseHeldOwnersAndCheckExtentBeforeReads(t *testing.T) {
	firstBytes := tableBytes(t, "alpha", "one")
	secondBytes := tableBytes(t, "beta", "two")
	first := &testFile{name: "000001.ldb", data: firstBytes}
	second := &testFile{name: "000002.sst", data: secondBytes}
	directory := &testFS{files: map[string]*testFile{first.name: first, second.name: second}}
	bindings := []storageleveldbtablecatalog.Table{binding(1, first.name, firstBytes), binding(2, second.name, secondBytes)}
	set, err := Open(directory, bindings)
	if err != nil {
		t.Fatal(err)
	}
	if len(directory.opens) != 2 || directory.opens[0] != first.name || directory.opens[1] != second.name {
		t.Fatalf("admission order=%v", directory.opens)
	}
	bindings[0].Name = "replacement.ldb"
	directory.files[first.name] = &testFile{name: first.name, data: tableBytes(t, "alpha", "replacement")}
	got, err := set.Lookup(metadata(1, uint64(len(firstBytes))), []byte("alpha"), 9)
	if err != nil || got.Kind != storageleveldbpoint.Value || string(got.Value) != "one" {
		t.Fatalf("held lookup=%+v, %v", got, err)
	}
	before := first.reads
	if _, err := set.Lookup(metadata(99, 0), []byte("alpha"), 9); err != ErrUnknownFileNumber {
		t.Fatalf("unknown number error=%v", err)
	}
	if _, err := set.Lookup(metadata(1, uint64(len(firstBytes)+1)), []byte("alpha"), 9); err != ErrDeclaredSizeMismatch {
		t.Fatalf("extent error=%v", err)
	}
	if first.reads != before {
		t.Fatalf("refused lookups read table: %d -> %d", before, first.reads)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	if first.closes != 1 || second.closes != 1 {
		t.Fatalf("close counts first=%d second=%d", first.closes, second.closes)
	}
	if _, err := set.Lookup(metadata(99, 0), nil, 9); err != fs.ErrClosed {
		t.Fatalf("closed lookup error=%v", err)
	}
}

func TestAddAdmitsAnyPositiveUniqueNumberAndPreservesAdmissionCloseOrder(t *testing.T) {
	firstBytes := tableBytes(t, "first", "one")
	addedBytes := tableBytes(t, "added", "two")
	first := &testFile{name: "000010.ldb", data: firstBytes}
	addedHigh := &testFile{name: "000020.ldb", data: addedBytes}
	addedLow := &testFile{name: "000005.ldb", data: addedBytes}
	var closeOrder []string
	first.closeOrder, addedHigh.closeOrder, addedLow.closeOrder = &closeOrder, &closeOrder, &closeOrder
	directory := &testFS{files: map[string]*testFile{first.name: first, addedHigh.name: addedHigh, addedLow.name: addedLow}}
	set, err := Open(directory, []storageleveldbtablecatalog.Table{binding(10, first.name, firstBytes)})
	if err != nil {
		t.Fatal(err)
	}
	if err := set.Add(directory, binding(20, addedHigh.name, addedBytes)); err != nil {
		t.Fatal(err)
	}
	if err := set.Add(directory, binding(5, addedLow.name, addedBytes)); err != nil {
		t.Fatalf("out-of-order addition: %v", err)
	}
	beforeOpens := len(directory.opens)
	if err := set.Add(directory, binding(20, addedHigh.name, addedBytes)); err != ErrDuplicateFileNumber {
		t.Fatalf("duplicate error=%v", err)
	}
	if len(directory.opens) != beforeOpens {
		t.Fatalf("known duplicate touched directory: opens %d -> %d", beforeOpens, len(directory.opens))
	}
	for _, number := range []uint64{5, 10, 20} {
		entry := map[uint64]struct {
			name string
			data []byte
		}{5: {"added", addedBytes}, 10: {"first", firstBytes}, 20: {"added", addedBytes}}[number]
		got, err := set.Lookup(metadata(number, uint64(len(entry.data))), []byte(entry.name), 9)
		if err != nil || got.Kind != storageleveldbpoint.Value {
			t.Fatalf("lookup number %d=(%+v,%v)", number, got, err)
		}
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	wantOrder := []string{addedLow.name, addedHigh.name, first.name}
	if !reflect.DeepEqual(closeOrder, wantOrder) {
		t.Fatalf("close order=%v, want %v", closeOrder, wantOrder)
	}
}

func TestAddRejectsZeroClosedAndBadCandidateWithoutAdoption(t *testing.T) {
	set, err := Open(nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	directory := &testFS{}
	if err := set.Add(directory, binding(0, "000000.ldb", nil)); err != ErrInvalidBindingOrder {
		t.Fatalf("zero number error=%v", err)
	}
	if len(directory.opens) != 0 {
		t.Fatalf("zero number touched directory: %v", directory.opens)
	}

	valid := tableBytes(t, "key", "value")
	badExtent := &testFile{name: "000001.ldb", data: valid}
	directory.files = map[string]*testFile{badExtent.name: badExtent}
	if err := set.Add(directory, binding(1, badExtent.name, append(bytes.Clone(valid), 0))); err != storageleveldbliveopen.ErrDeclaredSizeMismatch {
		t.Fatalf("bad extent error=%v", err)
	}
	if badExtent.closes != 1 {
		t.Fatalf("bad extent candidate closes=%d", badExtent.closes)
	}

	badCRCBytes := bytes.Clone(valid)
	badCRCBytes[len(badCRCBytes)-1] ^= 0xff
	badCRC := &testFile{name: "000002.ldb", data: badCRCBytes}
	directory.files[badCRC.name] = badCRC
	if err := set.Add(directory, binding(2, badCRC.name, badCRCBytes)); err == nil {
		t.Fatal("bad table checksum admitted")
	}
	if badCRC.closes != 1 {
		t.Fatalf("bad CRC candidate closes=%d", badCRC.closes)
	}
	badGeometryBytes := bytes.Clone(valid)
	footerAt := len(badGeometryBytes) - storagessttablefooter.FooterSize
	footer, err := storagessttablefooter.Decode(badGeometryBytes[footerAt:])
	if err != nil {
		t.Fatal(err)
	}
	footer.Index.Offset = uint64(len(badGeometryBytes) + 1)
	encodedFooter, err := storagessttablefooter.Encode(footer)
	if err != nil {
		t.Fatal(err)
	}
	copy(badGeometryBytes[footerAt:], encodedFooter)
	badGeometry := &testFile{name: "000003.ldb", data: badGeometryBytes}
	directory.files[badGeometry.name] = badGeometry
	if err := set.Add(directory, binding(3, badGeometry.name, badGeometryBytes)); err == nil {
		t.Fatal("bad table geometry admitted")
	}
	if badGeometry.closes != 1 {
		t.Fatalf("bad geometry candidate closes=%d", badGeometry.closes)
	}
	if _, err := set.Lookup(metadata(1, 0), nil, 0); err != ErrUnknownFileNumber {
		t.Fatalf("failed candidates changed set: %v", err)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	beforeOpens := len(directory.opens)
	if err := set.Add(directory, binding(3, "000003.ldb", valid)); err != fs.ErrClosed {
		t.Fatalf("closed Add error=%v", err)
	}
	if err := set.Add(directory, binding(0, "000000.ldb", nil)); err != fs.ErrClosed {
		t.Fatalf("closed zero-number Add error=%v", err)
	}
	if len(directory.opens) != beforeOpens {
		t.Fatalf("closed Add touched directory: %v", directory.opens)
	}
}

func FuzzAddNumberAdmission(f *testing.F) {
	f.Add([]byte{7, 5, 9, 7, 0})
	f.Add([]byte{0})
	f.Add([]byte{255, 1, 2})
	f.Fuzz(func(t *testing.T, numbers []byte) {
		if len(numbers) > 16 {
			t.Skip()
		}
		data := tableBytes(t, "key", "value")
		directory := &testFS{files: make(map[string]*testFile)}
		set, err := Open(nil, nil)
		if err != nil {
			t.Fatal(err)
		}
		admitted := make(map[uint64]*testFile)
		for _, raw := range numbers {
			number := uint64(raw)
			name := fmt.Sprintf("%06d.ldb", number)
			if directory.files[name] == nil {
				directory.files[name] = &testFile{name: name, data: data}
			}
			candidate := directory.files[name]
			err := set.Add(directory, binding(number, name, data))
			switch {
			case number == 0:
				if err != ErrInvalidBindingOrder {
					t.Fatalf("zero admission error=%v", err)
				}
			case admitted[number] != nil:
				if err != ErrDuplicateFileNumber {
					t.Fatalf("duplicate %d error=%v", number, err)
				}
			case err != nil:
				t.Fatalf("new number %d error=%v", number, err)
			default:
				admitted[number] = candidate
			}
		}
		for number := range admitted {
			got, err := set.Lookup(metadata(number, uint64(len(data))), []byte("key"), 9)
			if err != nil || got.Kind != storageleveldbpoint.Value || string(got.Value) != "value" {
				t.Fatalf("admitted lookup %d=(%+v,%v)", number, got, err)
			}
		}
		if err := set.Close(); err != nil {
			t.Fatal(err)
		}
		for number, file := range admitted {
			if file.closes != 1 {
				t.Fatalf("file %d close count=%d", number, file.closes)
			}
		}
	})
}

func TestAddValidationDoesNotBlockExistingLookup(t *testing.T) {
	firstBytes := tableBytes(t, "old", "value")
	addedBytes := tableBytes(t, "new", "value")
	first := &testFile{name: "000001.ldb", data: firstBytes}
	entered, release := make(chan struct{}), make(chan struct{})
	candidate := &testFile{name: "000002.ldb", data: addedBytes, entered: entered, release: release, blockNext: true}
	directory := &testFS{files: map[string]*testFile{first.name: first, candidate.name: candidate}}
	set, err := Open(directory, []storageleveldbtablecatalog.Table{binding(1, first.name, firstBytes)})
	if err != nil {
		t.Fatal(err)
	}
	added := make(chan error, 1)
	go func() { added <- set.Add(directory, binding(2, candidate.name, addedBytes)) }()
	<-entered
	lookup := make(chan error, 1)
	go func() {
		got, err := set.Lookup(metadata(1, uint64(len(firstBytes))), []byte("old"), 9)
		if err == nil && got.Kind != storageleveldbpoint.Value {
			err = errors.New("existing lookup returned no value")
		}
		lookup <- err
	}()
	select {
	case err := <-lookup:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(time.Second):
		t.Fatal("Add held the set lock during table validation")
	}
	close(release)
	if err := <-added; err != nil {
		t.Fatal(err)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestAddCloseDuringValidationRejectsAndClosesCandidate(t *testing.T) {
	firstBytes := tableBytes(t, "old", "value")
	addedBytes := tableBytes(t, "new", "value")
	first := &testFile{name: "000001.ldb", data: firstBytes}
	entered, release := make(chan struct{}), make(chan struct{})
	candidate := &testFile{name: "000002.ldb", data: addedBytes, entered: entered, release: release, blockNext: true}
	directory := &testFS{files: map[string]*testFile{first.name: first, candidate.name: candidate}}
	set, err := Open(directory, []storageleveldbtablecatalog.Table{binding(1, first.name, firstBytes)})
	if err != nil {
		t.Fatal(err)
	}
	added := make(chan error, 1)
	go func() { added <- set.Add(directory, binding(2, candidate.name, addedBytes)) }()
	<-entered
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	close(release)
	if err := <-added; err != fs.ErrClosed {
		t.Fatalf("Add after Close error=%v", err)
	}
	if candidate.closes != 1 {
		t.Fatalf("losing candidate close count=%d", candidate.closes)
	}
}

func TestConcurrentDuplicateAddsCloseLosingCandidateOnce(t *testing.T) {
	firstBytes := tableBytes(t, "old", "value")
	candidateBytes := tableBytes(t, "new", "value")
	first := &testFile{name: "000001.ldb", data: firstBytes}
	entered := []chan struct{}{make(chan struct{}), make(chan struct{})}
	release := make(chan struct{})
	candidates := []*testFile{
		{name: "000007.ldb", data: candidateBytes, entered: entered[0], release: release, blockNext: true},
		{name: "000007.ldb", data: candidateBytes, entered: entered[1], release: release, blockNext: true},
	}
	var opened atomic.Uint32
	directory := &testFS{files: map[string]*testFile{first.name: first}}
	directory.openFn = func(name string) (fs.File, error) {
		if name == first.name {
			return first, nil
		}
		index := opened.Add(1) - 1
		if int(index) >= len(candidates) {
			return nil, fs.ErrNotExist
		}
		return candidates[index], nil
	}
	set, err := Open(directory, []storageleveldbtablecatalog.Table{binding(1, first.name, firstBytes)})
	if err != nil {
		t.Fatal(err)
	}
	results := make(chan error, 2)
	for range candidates {
		go func() { results <- set.Add(directory, binding(7, candidates[0].name, candidateBytes)) }()
	}
	<-entered[0]
	<-entered[1]
	close(release)
	firstErr, secondErr := <-results, <-results
	if !((firstErr == nil && secondErr == ErrDuplicateFileNumber) || (secondErr == nil && firstErr == ErrDuplicateFileNumber)) {
		t.Fatalf("duplicate Add results=(%v,%v)", firstErr, secondErr)
	}
	closed := 0
	for _, candidate := range candidates {
		if candidate.closes != 0 {
			closed++
			if candidate.closes != 1 {
				t.Fatalf("candidate closed %d times", candidate.closes)
			}
		}
	}
	if closed != 1 {
		t.Fatalf("closed losing candidates=%d", closed)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	for _, candidate := range candidates {
		if candidate.closes != 1 {
			t.Fatalf("candidate final close count=%d", candidate.closes)
		}
	}
}

func TestAddDuplicateRefusalSurvivesLosingCandidateCloseError(t *testing.T) {
	data := tableBytes(t, "key", "value")
	closeErr := errors.New("candidate close failed")
	entered, release := make(chan struct{}), make(chan struct{})
	slow := &testFile{name: "000007.ldb", data: data, entered: entered, release: release, blockNext: true, closeErr: closeErr}
	fast := &testFile{name: "000007.ldb", data: data}
	var calls atomic.Uint32
	directory := &testFS{openFn: func(string) (fs.File, error) {
		if calls.Add(1) == 1 {
			return slow, nil
		}
		return fast, nil
	}}
	set, err := Open(nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	slowResult := make(chan error, 1)
	go func() { slowResult <- set.Add(directory, binding(7, slow.name, data)) }()
	<-entered
	if err := set.Add(directory, binding(7, fast.name, data)); err != nil {
		t.Fatalf("fast candidate admission=%v", err)
	}
	close(release)
	if err := <-slowResult; err != ErrDuplicateFileNumber {
		t.Fatalf("duplicate refusal replaced by candidate close error: %v", err)
	}
	if slow.closes != 1 {
		t.Fatalf("losing candidate close count=%d", slow.closes)
	}
	if err := set.Close(); err != nil {
		t.Fatalf("winner close error=%v", err)
	}
	if fast.closes != 1 {
		t.Fatalf("winning candidate close count=%d", fast.closes)
	}
}

func metadata(number, size uint64) storageleveldbfilerange.Metadata {
	return storageleveldbfilerange.Metadata{Number: number, FileSize: size}
}

func TestInvalidOrderRefusesBeforeOpenAndEmptySetIsValid(t *testing.T) {
	directory := &testFS{files: map[string]*testFile{}}
	for _, bindings := range [][]storageleveldbtablecatalog.Table{
		{{Number: 0, Name: "zero"}},
		{{Number: 2, Name: "two"}, {Number: 1, Name: "one"}},
		{{Number: 1, Name: "one"}, {Number: 1, Name: "duplicate"}},
	} {
		if _, err := Open(directory, bindings); err != ErrInvalidBindingOrder {
			t.Fatalf("invalid bindings error=%v", err)
		}
	}
	if len(directory.opens) != 0 {
		t.Fatalf("invalid input opened %v", directory.opens)
	}
	set, err := Open(nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	if err := (Set{}).Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenFailureClosesPreviouslyAdmittedOwnersInReverseOrder(t *testing.T) {
	firstBytes, secondBytes := tableBytes(t, "a", "1"), tableBytes(t, "b", "2")
	var closeOrder []string
	first := &testFile{name: "000001.ldb", data: firstBytes, closeErr: errors.New("cleanup"), closeOrder: &closeOrder}
	directory := &testFS{files: map[string]*testFile{first.name: first}}
	bindings := []storageleveldbtablecatalog.Table{binding(1, first.name, firstBytes), binding(2, "000002.ldb", secondBytes)}
	if _, err := Open(directory, bindings); err != fs.ErrNotExist {
		t.Fatalf("open error=%v", err)
	}
	if first.closes != 1 || len(directory.opens) != 2 || len(closeOrder) != 1 || closeOrder[0] != first.name {
		t.Fatalf("cleanup effects closes=%d opens=%v", first.closes, directory.opens)
	}
}

func TestOpenPanicClosesPreviouslyAdmittedOwnersAndPreservesPanic(t *testing.T) {
	firstBytes, secondBytes := tableBytes(t, "a", "1"), tableBytes(t, "b", "2")
	first := &testFile{name: "000001.ldb", data: firstBytes}
	directory := &testFS{files: map[string]*testFile{first.name: first}, panicName: "000002.ldb"}
	defer func() {
		if recovered := recover(); recovered != "admission panic" {
			t.Fatalf("panic=%v", recovered)
		}
		if first.closes != 1 {
			t.Fatalf("panic cleanup closes=%d", first.closes)
		}
	}()
	_, _ = Open(directory, []storageleveldbtablecatalog.Table{binding(1, first.name, firstBytes), binding(2, "000002.ldb", secondBytes)})
}

func TestCloseWaitsForAdmittedLookupAndCopiesShareClose(t *testing.T) {
	data := tableBytes(t, "key", "value")
	file := &testFile{name: "1.ldb", data: data, entered: make(chan struct{}), release: make(chan struct{})}
	set, err := Open(&testFS{files: map[string]*testFile{file.name: file}}, []storageleveldbtablecatalog.Table{binding(1, file.name, data)})
	if err != nil {
		t.Fatal(err)
	}
	file.mu.Lock()
	file.blockNext = true
	file.mu.Unlock()
	var lookup sync.WaitGroup
	lookup.Add(1)
	go func() { defer lookup.Done(); _, _ = set.Lookup(metadata(1, uint64(len(data))), []byte("key"), 5) }()
	<-file.entered
	copySet := set
	closed := make(chan error, 1)
	go func() { closed <- copySet.Close() }()
	select {
	case err := <-closed:
		t.Fatalf("Close returned during admitted lookup: %v", err)
	case <-time.After(20 * time.Millisecond):
	}
	close(file.release)
	lookup.Wait()
	if err := <-closed; err != nil {
		t.Fatal(err)
	}
	if err := set.Close(); err != nil {
		t.Fatal(err)
	}
	if file.closes != 1 {
		t.Fatalf("close count=%d", file.closes)
	}
}

func TestCloseContinuesAndMemoizesFirstReverseError(t *testing.T) {
	firstBytes, secondBytes := tableBytes(t, "a", "1"), tableBytes(t, "b", "2")
	closeErrFirst := errors.New("first close")
	closeErrSecond := errors.New("second close")
	first := &testFile{name: "000001.ldb", data: firstBytes, closeErr: closeErrFirst}
	second := &testFile{name: "000002.ldb", data: secondBytes, closeErr: closeErrSecond}
	var closeOrder []string
	first.closeOrder, second.closeOrder = &closeOrder, &closeOrder
	set, err := Open(&testFS{files: map[string]*testFile{first.name: first, second.name: second}}, []storageleveldbtablecatalog.Table{binding(1, first.name, firstBytes), binding(2, second.name, secondBytes)})
	if err != nil {
		t.Fatal(err)
	}
	copySet := set
	if got := set.Close(); got != closeErrSecond {
		t.Fatalf("first close result=%v", got)
	}
	if got := copySet.Close(); got != closeErrSecond {
		t.Fatalf("copied close result=%v", got)
	}
	if first.closes != 1 || second.closes != 1 {
		t.Fatalf("close counts=%d,%d", first.closes, second.closes)
	}
	if len(closeOrder) != 2 || closeOrder[0] != second.name || closeOrder[1] != first.name {
		t.Fatalf("close order=%v", closeOrder)
	}
}

func FuzzOpenRejectsInvalidBindingOrderBeforeFilesystem(f *testing.F) {
	f.Add([]byte{1, 1})
	f.Add([]byte{0})
	f.Add([]byte{3, 2, 1})
	f.Fuzz(func(t *testing.T, numbers []byte) {
		if len(numbers) > 32 {
			t.Skip()
		}
		bindings := make([]storageleveldbtablecatalog.Table, len(numbers))
		invalid := false
		for index, number := range numbers {
			bindings[index] = storageleveldbtablecatalog.Table{Number: uint64(number), Name: "unused"}
			if number == 0 || (index > 0 && number <= numbers[index-1]) {
				invalid = true
			}
		}
		directory := &testFS{files: map[string]*testFile{}}
		_, err := Open(directory, bindings)
		if invalid && (err != ErrInvalidBindingOrder || len(directory.opens) != 0) {
			t.Fatalf("invalid order result: err=%v opens=%v", err, directory.opens)
		}
	})
}
