package storageleveldblivetablepoint

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"math"
	"sync"
	"testing"
	"time"

	storageleveldbdatafileopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-data-file-open"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbliveopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-open"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
	storageleveldbpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstcoverage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-coverage"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
	storagessttableindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index"
)

type tableBlock struct {
	entries []storagesstrestartblock.Entry
	sep     []byte
}

type memFS struct {
	mu    sync.Mutex
	files map[string]*memFile
	opens int
}

func (directory *memFS) Open(name string) (fs.File, error) {
	directory.mu.Lock()
	defer directory.mu.Unlock()
	directory.opens++
	file, ok := directory.files[name]
	if !ok {
		return nil, fs.ErrNotExist
	}
	return file, nil
}

type readCall struct {
	offset int64
	size   int
}

type memFile struct {
	mu        sync.Mutex
	name      string
	data      []byte
	reads     []readCall
	faults    map[int]error
	panics    map[int]any
	closeErr  error
	closes    int
	blockAt   int64
	blockNext bool
	entered   chan struct{}
	release   chan struct{}
}

func (file *memFile) Stat() (fs.FileInfo, error) {
	return memInfo{name: file.name, size: int64(len(file.data))}, nil
}
func (file *memFile) Read([]byte) (int, error) { return 0, io.EOF }

func (file *memFile) ReadAt(destination []byte, offset int64) (int, error) {
	file.mu.Lock()
	file.reads = append(file.reads, readCall{offset: offset, size: len(destination)})
	call := len(file.reads)
	if value, ok := file.panics[call]; ok {
		file.mu.Unlock()
		panic(value)
	}
	if err := file.faults[call]; err != nil {
		file.mu.Unlock()
		return 0, err
	}
	block := file.blockNext && offset == file.blockAt
	entered, release := file.entered, file.release
	if block {
		file.blockNext = false
	}
	file.mu.Unlock()
	if block {
		close(entered)
		<-release
	}
	if offset < 0 || offset > int64(len(file.data)) || int64(len(destination)) > int64(len(file.data))-offset {
		return 0, io.EOF
	}
	return copy(destination, file.data[offset:offset+int64(len(destination))]), nil
}

func (file *memFile) Close() error {
	file.mu.Lock()
	defer file.mu.Unlock()
	file.closes++
	return file.closeErr
}

func (file *memFile) stats() ([]readCall, int) {
	file.mu.Lock()
	defer file.mu.Unlock()
	return append([]readCall(nil), file.reads...), file.closes
}

type memInfo struct {
	name string
	size int64
}

func (info memInfo) Name() string       { return info.name }
func (info memInfo) Size() int64        { return info.size }
func (info memInfo) Mode() fs.FileMode  { return 0o600 }
func (info memInfo) ModTime() time.Time { return time.Time{} }
func (info memInfo) IsDir() bool        { return false }
func (info memInfo) Sys() any           { return nil }

type tableFixture struct {
	data    []byte
	blocks  []tableBlock
	offsets []int64
}

func internal(user []byte, sequence uint64, kind storageleveldbinternalkey.Kind) []byte {
	key := append([]byte(nil), user...)
	var tag [8]byte
	binary.LittleEndian.PutUint64(tag[:], sequence<<8|uint64(kind))
	return append(key, tag[:]...)
}

func buildTable(t *testing.T, blocks []tableBlock, indexKeys [][]byte) tableFixture {
	t.Helper()
	var data []byte
	fixture := tableFixture{blocks: blocks, offsets: make([]int64, len(blocks))}
	dataHandles := make([]storagesstblockhandle.Handle, len(blocks))
	for position, block := range blocks {
		payload, err := storagesstrestartblock.Encode(block.entries, 1)
		if err != nil {
			t.Fatal(err)
		}
		frame, err := storagesstblocktrailer.Encode(payload)
		if err != nil {
			t.Fatal(err)
		}
		fixture.offsets[position] = int64(len(data))
		dataHandles[position] = storagesstblockhandle.Handle{Offset: uint64(len(data)), Size: uint64(len(payload))}
		data = append(data, frame...)
	}
	metaPayload, err := storagesstrestartblock.Encode(nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	metaFrame, err := storagesstblocktrailer.Encode(metaPayload)
	if err != nil {
		t.Fatal(err)
	}
	metaHandle := storagesstblockhandle.Handle{Offset: uint64(len(data)), Size: uint64(len(metaPayload))}
	data = append(data, metaFrame...)
	indexEntries := make([]storagessttableindex.Entry, len(indexKeys))
	for position, key := range indexKeys {
		indexEntries[position] = storagessttableindex.Entry{Key: key, Handle: dataHandles[position]}
	}
	indexPayload, err := storagessttableindex.Encode(indexEntries)
	if err != nil {
		t.Fatal(err)
	}
	indexFrame, err := storagesstblocktrailer.Encode(indexPayload)
	if err != nil {
		t.Fatal(err)
	}
	indexHandle := storagesstblockhandle.Handle{Offset: uint64(len(data)), Size: uint64(len(indexPayload))}
	data = append(data, indexFrame...)
	footer, err := storagessttablefooter.Encode(storagessttablefooter.Footer{Metaindex: metaHandle, Index: indexHandle})
	if err != nil {
		t.Fatal(err)
	}
	fixture.data = append(data, footer...)
	return fixture
}

func validFixture(t *testing.T) tableFixture {
	t.Helper()
	blocks := []tableBlock{
		{entries: []storagesstrestartblock.Entry{
			{Key: internal([]byte("a"), 1, storageleveldbinternalkey.Value), Value: []byte("a-value")},
			{Key: internal([]byte("c"), 1, storageleveldbinternalkey.Value), Value: []byte("c-value")},
		}, sep: internal([]byte("d"), 0, storageleveldbinternalkey.Deletion)},
		{entries: []storagesstrestartblock.Entry{
			{Key: internal([]byte("k"), 8, storageleveldbinternalkey.Value), Value: []byte("new")},
			{Key: internal([]byte("k"), 5, storageleveldbinternalkey.Value), Value: []byte{}},
			{Key: internal([]byte("k"), 5, storageleveldbinternalkey.Deletion)},
			{Key: internal([]byte("k"), 4, storageleveldbinternalkey.Deletion)},
			{Key: internal([]byte("z"), 1, storageleveldbinternalkey.Value), Value: []byte("last")},
		}, sep: internal([]byte("z"), 1, storageleveldbinternalkey.Value)},
	}
	return buildTable(t, blocks, [][]byte{blocks[0].sep, blocks[1].sep})
}

func newFS(fixture tableFixture) (*memFS, *memFile, storageleveldbtablecatalog.Table) {
	file := &memFile{name: "000007.sst", data: fixture.data}
	directory := &memFS{files: map[string]*memFile{file.name: file}}
	binding := storageleveldbtablecatalog.Table{Number: 7, Name: file.name, DeclaredSize: uint64(len(file.data))}
	return directory, file, binding
}

func TestOpenVerifiesCoverageAndHoldsExactTableForSnapshotLookup(t *testing.T) {
	fixture := validFixture(t)
	directory, held, binding := newFS(fixture)
	table, err := Open(directory, binding)
	if err != nil {
		t.Fatal(err)
	}
	reads, closes := held.stats()
	if directory.opens != 1 || closes != 0 || len(reads) != 6 {
		t.Fatalf("admission effects: opens=%d reads=%d closes=%d, want one open, six reads, no close", directory.opens, len(reads), closes)
	}
	for _, test := range []struct {
		key      string
		snapshot uint64
		kind     storageleveldbpoint.Kind
		sequence uint64
		value    string
	}{
		{key: "k", snapshot: 8, kind: storageleveldbpoint.Value, sequence: 8, value: "new"},
		{key: "k", snapshot: 5, kind: storageleveldbpoint.Value, sequence: 5, value: ""},
		{key: "k", snapshot: 4, kind: storageleveldbpoint.Deleted, sequence: 4},
	} {
		got, err := table.Lookup([]byte(test.key), test.snapshot)
		if err != nil || got.Kind != test.kind || got.Sequence != test.sequence || string(got.Value) != test.value {
			t.Fatalf("Lookup(%q,%d)=%+v,%v; want kind=%v sequence=%d value=%q", test.key, test.snapshot, got, err, test.kind, test.sequence, test.value)
		}
	}
	missing, err := table.Lookup([]byte("not-present"), 1)
	if err != nil || !zeroResult(missing) {
		t.Fatalf("missing lookup=%+v,%v", missing, err)
	}
	copyOfTable := table
	if err := table.Close(); err != nil {
		t.Fatal(err)
	}
	if err := copyOfTable.Close(); err != nil {
		t.Fatal(err)
	}
	_, closes = held.stats()
	if closes != 1 {
		t.Fatalf("held close count=%d, want one", closes)
	}
	if got, err := copyOfTable.Lookup([]byte("k"), math.MaxUint64); !zeroResult(got) || err != fs.ErrClosed {
		t.Fatalf("closed/overflow lookup=%+v,%v", got, err)
	}
}

func TestOpenBindsExactIdentityAcrossDirectoryReplacement(t *testing.T) {
	fixture := validFixture(t)
	directory, held, binding := newFS(fixture)
	table, err := Open(directory, binding)
	if err != nil {
		t.Fatal(err)
	}
	replacement := &memFile{name: held.name, data: bytes.Repeat([]byte{0xff}, len(held.data))}
	directory.mu.Lock()
	directory.files[held.name] = replacement
	directory.mu.Unlock()
	got, err := table.Lookup([]byte("k"), 5)
	if err != nil || got.Kind != storageleveldbpoint.Value || got.Sequence != 5 {
		t.Fatalf("held lookup after replacement=%+v,%v", got, err)
	}
	_, oldCloses := held.stats()
	_, newCloses := replacement.stats()
	if oldCloses != 0 || newCloses != 0 {
		t.Fatalf("before close old/new closes=%d/%d", oldCloses, newCloses)
	}
	if err := table.Close(); err != nil {
		t.Fatal(err)
	}
	_, oldCloses = held.stats()
	_, newCloses = replacement.stats()
	if oldCloses != 1 || newCloses != 0 {
		t.Fatalf("after close old/new closes=%d/%d", oldCloses, newCloses)
	}
}

func TestOpenPreservesIdentityAndCoverageFailuresAndCloses(t *testing.T) {
	fixture := validFixture(t)
	_, held, binding := newFS(fixture)
	wrongBinding := binding
	wrongBinding.DeclaredSize++
	directory := &memFS{files: map[string]*memFile{held.name: held}}
	if table, err := Open(directory, wrongBinding); table.state != nil || !errors.Is(err, storageleveldbliveopen.ErrDeclaredSizeMismatch) {
		t.Fatalf("extent mismatch=%+v,%v", table, err)
	}
	_, closes := held.stats()
	if closes != 1 {
		t.Fatalf("extent mismatch close count=%d", closes)
	}

	badBlocks := validFixture(t)
	bad := buildTable(t, badBlocks.blocks, [][]byte{
		internal([]byte("b"), 0, storageleveldbinternalkey.Value),
		badBlocks.blocks[1].sep,
	})
	badDir, badFile, badBinding := newFS(bad)
	if table, err := Open(badDir, badBinding); table.state != nil || err != storagesstcoverage.ErrSeparatorBeforeBlock {
		t.Fatalf("bad coverage=%+v,%v", table, err)
	}
	_, closes = badFile.stats()
	if closes != 1 {
		t.Fatalf("coverage refusal close count=%d", closes)
	}
}

func TestOpenConstructionReadFaultClosesOnceAndKeepsPrimary(t *testing.T) {
	fixture := validFixture(t)
	_, file, binding := newFS(fixture)
	fault := errors.New("coverage read failure")
	file.faults = map[int]error{3: fault}
	file.closeErr = errors.New("close failure")
	directory := &memFS{files: map[string]*memFile{file.name: file}}
	if table, err := Open(directory, binding); table.state != nil || err != fault {
		t.Fatalf("construction fault=%+v,%v; want primary error", table, err)
	}
	reads, closes := file.stats()
	if len(reads) != 3 || closes != 1 {
		t.Fatalf("failed admission effects reads=%d closes=%d", len(reads), closes)
	}
}

func TestOpenPanickingCoverageReadClosesBeforeRethrowing(t *testing.T) {
	fixture := validFixture(t)
	_, file, binding := newFS(fixture)
	file.panics = map[int]any{3: "coverage panic"}
	directory := &memFS{files: map[string]*memFile{file.name: file}}
	func() {
		defer func() {
			if got := recover(); got != "coverage panic" {
				t.Fatalf("recovered panic=%v", got)
			}
		}()
		_, _ = Open(directory, binding)
		t.Fatal("Open did not propagate coverage panic")
	}()
	_, closes := file.stats()
	if closes != 1 {
		t.Fatalf("panic cleanup close count=%d", closes)
	}
}

func TestLookupPreservesCandidateAndSuccessorReadErrors(t *testing.T) {
	for _, test := range []struct {
		name      string
		faultCall int
		wantReads int
	}{
		{name: "candidate", faultCall: 7, wantReads: 1},
		{name: "successor", faultCall: 8, wantReads: 2},
	} {
		t.Run(test.name, func(t *testing.T) {
			fixture := validFixture(t)
			directory, file, binding := newFS(fixture)
			table, err := Open(directory, binding)
			if err != nil {
				t.Fatal(err)
			}
			fault := errors.New("lookup read fault")
			file.mu.Lock()
			file.faults = map[int]error{test.faultCall: fault}
			file.mu.Unlock()
			before, _ := file.stats()
			got, err := table.Lookup([]byte("d"), 0)
			if !zeroResult(got) || err != fault {
				t.Fatalf("Lookup=%+v,%v, want exact read error", got, err)
			}
			after, _ := file.stats()
			if len(after)-len(before) != test.wantReads {
				t.Fatalf("lookup read count=%d, want %d", len(after)-len(before), test.wantReads)
			}
			if err := table.Close(); err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestCloseWaitsForTwoBlockLookupAndMemoizesError(t *testing.T) {
	fixture := validFixture(t)
	directory, file, binding := newFS(fixture)
	table, err := Open(directory, binding)
	if err != nil {
		t.Fatal(err)
	}
	file.mu.Lock()
	file.blockAt = fixture.offsets[1]
	file.blockNext = true
	file.entered = make(chan struct{})
	file.release = make(chan struct{})
	entered := file.entered
	release := file.release
	file.mu.Unlock()
	lookupDone := make(chan storageleveldbpoint.Result, 1)
	lookupErr := make(chan error, 1)
	go func() {
		result, err := table.Lookup([]byte("d"), 0)
		lookupDone <- result
		lookupErr <- err
	}()
	select {
	case <-entered:
	case <-time.After(3 * time.Second):
		t.Fatal("successor block read did not start")
	}
	closeErr := errors.New("held close error")
	file.mu.Lock()
	file.closeErr = closeErr
	file.mu.Unlock()
	closeDone := make(chan error, 1)
	go func() { closeDone <- table.Close() }()
	select {
	case err := <-closeDone:
		t.Fatalf("Close returned before in-flight two-block Lookup: %v", err)
	case <-time.After(20 * time.Millisecond):
	}
	close(release)
	result := <-lookupDone
	err = <-lookupErr
	if !zeroResult(result) || err != nil {
		t.Fatalf("gap lookup=%+v,%v", result, err)
	}
	if err := <-closeDone; err != closeErr {
		t.Fatalf("Close error=%v, want %v", err, closeErr)
	}
	if err := table.Close(); err != closeErr {
		t.Fatalf("repeated Close error=%v, want %v", err, closeErr)
	}
	if got, err := table.Lookup(nil, math.MaxUint64); !zeroResult(got) || err != fs.ErrClosed {
		t.Fatalf("post-close invalid query=%+v,%v", got, err)
	}
	_, closes := file.stats()
	if closes != 1 {
		t.Fatalf("held close count=%d", closes)
	}
}

func TestConcurrentLookupsShareHeldFile(t *testing.T) {
	fixture := validFixture(t)
	directory, file, binding := newFS(fixture)
	table, err := Open(directory, binding)
	if err != nil {
		t.Fatal(err)
	}
	var group sync.WaitGroup
	for worker := 0; worker < 16; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 25; i++ {
				result, err := table.Lookup([]byte("k"), 5)
				if err != nil || result.Kind != storageleveldbpoint.Value || result.Sequence != 5 {
					t.Errorf("concurrent lookup=%+v,%v", result, err)
					return
				}
			}
		}()
	}
	group.Wait()
	if err := table.Close(); err != nil {
		t.Fatal(err)
	}
	_, closes := file.stats()
	if closes != 1 {
		t.Fatalf("concurrent close count=%d", closes)
	}
}

func TestZeroTableCloseAndLookup(t *testing.T) {
	var table Table
	if err := table.Close(); err != nil {
		t.Fatalf("zero Close=%v", err)
	}
	if result, err := table.Lookup(nil, math.MaxUint64); !zeroResult(result) || err != fs.ErrClosed {
		t.Fatalf("zero Lookup=%+v,%v", result, err)
	}
}

func TestBindingIdentityValidationPrecedesOpen(t *testing.T) {
	fixture := validFixture(t)
	directory, _, binding := newFS(fixture)
	binding.Name = "000008.sst"
	if table, err := Open(directory, binding); table.state != nil || err != storageleveldbdatafileopen.ErrIdentityMismatch {
		t.Fatalf("identity mismatch=%+v,%v", table, err)
	}
	directory.mu.Lock()
	opens := directory.opens
	directory.mu.Unlock()
	if opens != 0 {
		t.Fatalf("identity mismatch opened %d files", opens)
	}
}

func FuzzLookupSnapshot(f *testing.F) {
	f.Add([]byte("k"), uint64(5))
	f.Add([]byte("absent"), uint64(1))
	f.Add([]byte{}, uint64(0))
	f.Fuzz(func(t *testing.T, user []byte, snapshot uint64) {
		if len(user) > 1024 || snapshot > storageleveldbinternalkey.MaxSequence {
			return
		}
		fixture := validFixture(t)
		directory, _, binding := newFS(fixture)
		table, err := Open(directory, binding)
		if err != nil {
			t.Fatal(err)
		}
		defer table.Close()
		result, err := table.Lookup(user, snapshot)
		if err != nil {
			t.Fatal(err)
		}
		want := referenceLookup(fixture, user, snapshot)
		if !equalResult(result, want) {
			t.Fatalf("Lookup(%x@%d)=%+v, want %+v", user, snapshot, result, want)
		}
	})
}

func referenceLookup(fixture tableFixture, user []byte, snapshot uint64) storageleveldbpoint.Result {
	probe := internal(user, snapshot, storageleveldbinternalkey.Value)
	for _, block := range fixture.blocks {
		for _, entry := range block.entries {
			order, err := storageleveldbinternalkey.Compare(entry.Key, probe)
			if err != nil {
				panic(err)
			}
			if order < 0 {
				continue
			}
			parsed, err := storageleveldbinternalkey.Parse(entry.Key)
			if err != nil {
				panic(err)
			}
			if !bytes.Equal(parsed.UserKey, user) {
				return storageleveldbpoint.Result{}
			}
			if parsed.Kind == storageleveldbinternalkey.Deletion {
				return storageleveldbpoint.Result{Kind: storageleveldbpoint.Deleted, Sequence: parsed.Sequence}
			}
			return storageleveldbpoint.Result{Kind: storageleveldbpoint.Value, Sequence: parsed.Sequence, Value: bytes.Clone(entry.Value)}
		}
	}
	return storageleveldbpoint.Result{}
}

func equalResult(left, right storageleveldbpoint.Result) bool {
	return left.Kind == right.Kind && left.Sequence == right.Sequence && bytes.Equal(left.Value, right.Value)
}

func zeroResult(result storageleveldbpoint.Result) bool {
	return result.Kind == storageleveldbpoint.Missing && result.Sequence == 0 && result.Value == nil
}

func ExampleTable_Lookup() {
	fmt.Println("Lookup checks the held file at one snapshot")
	// Output: Lookup checks the held file at one snapshot
}
