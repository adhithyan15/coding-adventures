package storageleveldbdirectoryrecovery

import (
	"encoding/binary"
	"errors"
	"io/fs"
	"reflect"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"testing/fstest"
	"time"

	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
)

type observedFS struct {
	fstest.MapFS
	events       []string
	entries      []fs.DirEntry
	listingErr   error
	listingCalls int
}

type concurrentFS struct {
	fstest.MapFS
	listings atomic.Int32
}

func (directory *concurrentFS) ReadDir(name string) ([]fs.DirEntry, error) {
	directory.listings.Add(1)
	return directory.MapFS.ReadDir(name)
}

func (directory *observedFS) Open(name string) (fs.File, error) {
	directory.events = append(directory.events, "open:"+name)
	return directory.MapFS.Open(name)
}

func (directory *observedFS) ReadDir(name string) ([]fs.DirEntry, error) {
	directory.listingCalls++
	directory.events = append(directory.events, "list:"+name)
	if directory.listingErr != nil {
		return nil, directory.listingErr
	}
	if directory.entries != nil {
		return directory.entries, nil
	}
	return directory.MapFS.ReadDir(name)
}

type listedEntry struct {
	name string
	mode fs.FileMode
}

func (entry listedEntry) Name() string      { return entry.name }
func (entry listedEntry) IsDir() bool       { return entry.mode.IsDir() }
func (entry listedEntry) Type() fs.FileMode { return entry.mode.Type() }
func (entry listedEntry) Info() (fs.FileInfo, error) {
	return listedInfo{name: entry.name, mode: entry.mode}, nil
}

type listedInfo struct {
	name string
	mode fs.FileMode
}

func (info listedInfo) Name() string       { return info.name }
func (info listedInfo) Size() int64        { return 0 }
func (info listedInfo) Mode() fs.FileMode  { return info.mode }
func (info listedInfo) ModTime() time.Time { return time.Time{} }
func (info listedInfo) IsDir() bool        { return info.mode.IsDir() }
func (info listedInfo) Sys() any           { return nil }

func testDirectory(t *testing.T) *observedFS {
	t.Helper()
	return testDirectoryWithEdit(t, storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("leveldb.BytewiseComparator")},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 5},
	})
}

func testDirectoryWithEdit(t *testing.T, edit storageleveldbversionedit.Edit) *observedFS {
	t.Helper()
	manifest, err := storageleveldbversionedit.Encode(edit, 1024, 128)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, manifest)
	if err != nil {
		t.Fatal(err)
	}
	return &observedFS{MapFS: fstest.MapFS{
		"CURRENT":    &fstest.MapFile{Data: []byte("MANIFEST-7\n")},
		"MANIFEST-7": &fstest.MapFile{Data: frame},
		"000003.log": &fstest.MapFile{Data: nil},
	}}
}

func testLimits() Limits {
	return Limits{
		Manifest: storageleveldbheldversionrecovery.Limits{MaxRecordBytes: 1024, MaxEntries: 32, MaxFieldBytes: 128},
		WAL:      storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 1024, MaxOperations: 32, MaxFieldBytes: 128},
	}
}

func TestRecoverOrdersManifestBeforeSingleListing(t *testing.T) {
	directory := testDirectory(t)
	directory.entries = []fs.DirEntry{listedEntry{name: "CURRENT"}, listedEntry{name: "MANIFEST-7"}, listedEntry{name: "000003.log"}}
	got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if directory.listingCalls != 1 {
		t.Fatalf("ReadDir calls=%d, want 1", directory.listingCalls)
	}
	wantEvents := []string{"open:CURRENT", "open:MANIFEST-7", "list:.", "open:000003.log"}
	if !reflect.DeepEqual(directory.events, wantEvents) {
		t.Fatalf("events=%q, want %q", directory.events, wantEvents)
	}
	if got.Manifest.Pointer.Name != "MANIFEST-7" || got.Manifest.Snapshot.Counters.LastSequence != 5 || got.LastSequence != 5 {
		t.Fatalf("recovered=%+v", got)
	}
	if got.Tables != nil || len(got.WAL.Runs) != 1 || got.WAL.Runs[0].Log.Name != "000003.log" || got.WAL.HasSequence {
		t.Fatalf("unexpected catalog result: %+v", got)
	}
}

func TestDiscoverReturnsDetachedCatalogWithoutWALReads(t *testing.T) {
	directory := testDirectory(t)
	directory.entries = []fs.DirEntry{
		listedEntry{name: "CURRENT"}, listedEntry{name: "MANIFEST-7"},
		listedEntry{name: "000003.log"}, listedEntry{name: "notes.txt"},
	}
	got, err := Discover(directory, "leveldb.BytewiseComparator", testLimits().Manifest)
	if err != nil {
		t.Fatal(err)
	}
	if got.Manifest.Pointer.Name != "MANIFEST-7" || len(got.Tables) != 0 || len(got.Logs) != 1 || got.Logs[0].Name != "000003.log" {
		t.Fatalf("discovery=%+v", got)
	}
	wantPrefix := []string{"open:CURRENT", "open:MANIFEST-7", "list:."}
	if !reflect.DeepEqual(directory.events, wantPrefix) {
		t.Fatalf("events=%q, want exact discovery prefix %q", directory.events, wantPrefix)
	}
}

func TestRecoverManifestRefusalStopsBeforeListing(t *testing.T) {
	directory := testDirectory(t)
	directory.MapFS["CURRENT"].Data = []byte("broken\n")
	got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	if err == nil || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("Recover=(%+v,%v), want zero and refusal", got, err)
	}
	if directory.listingCalls != 0 || !reflect.DeepEqual(directory.events, []string{"open:CURRENT"}) {
		t.Fatalf("listing=%d events=%q", directory.listingCalls, directory.events)
	}
}

func TestRecoverListingFailureAndMalformedEntriesAreAtomic(t *testing.T) {
	listingErr := errors.New("listing device failure")
	t.Run("listing error identity", func(t *testing.T) {
		directory := testDirectory(t)
		directory.listingErr = listingErr
		got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
		if err != listingErr || !reflect.DeepEqual(got, Recovered{}) || directory.listingCalls != 1 {
			t.Fatalf("Recover=(%+v,%v), calls=%d", got, err, directory.listingCalls)
		}
	})
	for _, name := range []string{"", ".", "..", "sub/file", "bad\x00name"} {
		t.Run("malformed "+name, func(t *testing.T) {
			directory := testDirectory(t)
			directory.entries = []fs.DirEntry{listedEntry{name: name}}
			got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
			if err != ErrInvalidEntryBasename || !reflect.DeepEqual(got, Recovered{}) || directory.listingCalls != 1 {
				t.Fatalf("Recover=(%+v,%v), calls=%d", got, err, directory.listingCalls)
			}
		})
	}
	t.Run("nil entry", func(t *testing.T) {
		directory := testDirectory(t)
		directory.entries = []fs.DirEntry{nil}
		got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
		if err != ErrNilDirectoryEntry || !reflect.DeepEqual(got, Recovered{}) {
			t.Fatalf("Recover=(%+v,%v)", got, err)
		}
	})
}

func TestRecoverIgnoresDirectoryEntryKindAndUnixBackslashName(t *testing.T) {
	directory := testDirectory(t)
	directory.entries = []fs.DirEntry{listedEntry{name: "notes.txt", mode: fs.ModeDir}, listedEntry{name: `unrelated\name`}}
	got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	if err != nil || got.Manifest.Pointer.Name != "MANIFEST-7" {
		t.Fatalf("Recover=(%+v,%v)", got, err)
	}
}

func TestRecoverRejectsNilDirectoryBeforeAccess(t *testing.T) {
	var directory *observedFS
	got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	if err != ErrNilDirectory || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("Recover=(%+v,%v)", got, err)
	}
}

func TestLastSequenceUsesManifestWhenWALSequenceAbsent(t *testing.T) {
	directory := testDirectory(t)
	directory.entries = []fs.DirEntry{listedEntry{name: "000003.log"}}
	got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	if err != nil || got.LastSequence != 5 {
		t.Fatalf("Recover=(%+v,%v), want sequence 5", got, err)
	}
}

func TestLiveTablesAndWALSequenceArePublishedTogether(t *testing.T) {
	smallest, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte("a"), Sequence: 1, Kind: storageleveldbinternalkey.Value})
	if err != nil {
		t.Fatal(err)
	}
	largest, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte("z"), Sequence: 1, Kind: storageleveldbinternalkey.Value})
	if err != nil {
		t.Fatal(err)
	}
	directory := testDirectoryWithEdit(t, storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("leveldb.BytewiseComparator")},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 5},
		NewFiles:       []storageleveldbversionedit.NewFile{{Level: 0, Number: 4, FileSize: 20, Smallest: smallest, Largest: largest}},
	})
	directory.MapFS["000004.ldb"] = &fstest.MapFile{Data: make([]byte, 20)}
	batch := make([]byte, 16)
	binary.LittleEndian.PutUint64(batch[:8], 12)
	binary.LittleEndian.PutUint32(batch[8:12], 1)
	batch[12] = 1 // Put
	batch[13] = 1 // key length
	batch[14] = 'k'
	batch[15] = 0 // empty value length
	wal, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, batch)
	if err != nil {
		t.Fatal(err)
	}
	directory.MapFS["000003.log"] = &fstest.MapFile{Data: wal}
	directory.entries = []fs.DirEntry{listedEntry{name: "000004.ldb"}, listedEntry{name: "000003.log"}}

	got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if len(got.Tables) != 1 || got.Tables[0] != (storageleveldbtablecatalog.Table{Number: 4, Name: "000004.ldb", DeclaredSize: 20}) {
		t.Fatalf("tables=%+v", got.Tables)
	}
	if len(got.WAL.Runs) != 1 || !got.WAL.HasSequence || got.WAL.LastSequence != 12 || got.LastSequence != 12 {
		t.Fatalf("WAL=%+v overall sequence=%d", got.WAL, got.LastSequence)
	}
}

func TestLiveTableBindingRefusalPrecedesWALOpen(t *testing.T) {
	smallest, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte("a"), Sequence: 1, Kind: storageleveldbinternalkey.Value})
	if err != nil {
		t.Fatal(err)
	}
	largest, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte("z"), Sequence: 1, Kind: storageleveldbinternalkey.Value})
	if err != nil {
		t.Fatal(err)
	}
	directory := testDirectoryWithEdit(t, storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("leveldb.BytewiseComparator")},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 5},
		NewFiles:       []storageleveldbversionedit.NewFile{{Level: 0, Number: 4, FileSize: 20, Smallest: smallest, Largest: largest}},
	})
	directory.entries = []fs.DirEntry{listedEntry{name: "000003.log"}, listedEntry{name: "3.log"}}
	got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	if err != storageleveldbtablecatalog.ErrMissingTable || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("Recover=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(directory.events, []string{"open:CURRENT", "open:MANIFEST-7", "list:."}) {
		t.Fatalf("events=%q, WAL opened before table refusal", directory.events)
	}
}

func TestSelectedWALFailureIsNestedAndDiscardsManifest(t *testing.T) {
	directory := testDirectory(t)
	directory.entries = []fs.DirEntry{listedEntry{name: "000003.log"}}
	delete(directory.MapFS, "000003.log")
	got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	var failure *storageleveldbwalcatalogrecovery.FileError
	if !errors.As(err, &failure) || failure.Stage != storageleveldbwalcatalogrecovery.StageOpen || failure.Log.Name != "000003.log" || !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("error=%#v", err)
	}
	if !reflect.DeepEqual(got, Recovered{}) || directory.listingCalls != 1 {
		t.Fatalf("Recover=(%+v,%v), listings=%d", got, err, directory.listingCalls)
	}
}

func TestConcurrentReadOnlyRecoveriesShareCallerDirectory(t *testing.T) {
	base := testDirectory(t)
	directory := &concurrentFS{MapFS: base.MapFS}
	const workers = 16
	results := make([]Recovered, workers)
	errorsSeen := make([]error, workers)
	var wait sync.WaitGroup
	for index := range workers {
		wait.Add(1)
		go func() {
			defer wait.Done()
			results[index], errorsSeen[index] = Recover(directory, "leveldb.BytewiseComparator", testLimits())
		}()
	}
	wait.Wait()
	if directory.listings.Load() != workers {
		t.Fatalf("listing calls=%d, want %d", directory.listings.Load(), workers)
	}
	for index := range workers {
		if errorsSeen[index] != nil || !reflect.DeepEqual(results[index], results[0]) {
			t.Fatalf("recovery %d differs: (%+v,%v), first (%+v,%v)", index, results[index], errorsSeen[index], results[0], errorsSeen[0])
		}
	}
}

func FuzzDirectoryEntryBasename(f *testing.F) {
	for _, seed := range []string{"CURRENT", "000003.log", "000008.ldb", "", ".", "../x", "a/b", `unrelated\name`} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, name string) {
		directory := testDirectory(t)
		if strings.HasSuffix(name, ".log") {
			directory.MapFS[name] = &fstest.MapFile{Data: nil}
		}
		directory.entries = []fs.DirEntry{listedEntry{name: name}}
		got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
		if !validBasename(name) {
			if err != ErrInvalidEntryBasename || !reflect.DeepEqual(got, Recovered{}) {
				t.Fatalf("invalid %q: Recover=(%+v,%v)", name, got, err)
			}
			return
		}
		if err != nil || directory.listingCalls != 1 {
			t.Fatalf("valid basename %q: Recover=(%+v,%v), listings=%d", name, got, err, directory.listingCalls)
		}
	})
}
