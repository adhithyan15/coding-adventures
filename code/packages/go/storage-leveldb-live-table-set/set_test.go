package storageleveldblivetableset

import (
	"encoding/binary"
	"errors"
	"io"
	"io/fs"
	"sync"
	"testing"
	"time"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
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
	opens     []string
	panicName string
}

func (directory *testFS) Open(name string) (fs.File, error) {
	directory.mu.Lock()
	defer directory.mu.Unlock()
	directory.opens = append(directory.opens, name)
	if name == directory.panicName {
		panic("admission panic")
	}
	file := directory.files[name]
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
	file.mu.Unlock()
	block := file.blockNext && entered != nil
	if block {
		file.blockNext = false
	}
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
