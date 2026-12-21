package storageleveldbdirectoryrecovery

import (
	"encoding/binary"
	"errors"
	"io"
	"io/fs"
	"reflect"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"testing/fstest"
	"time"

	storageboundeddirectorylisting "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bounded-directory-listing"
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

type boundedStream struct {
	entries  []fs.DirEntry
	index    int
	closed   int
	closeErr error
}

type nilMapFS map[string]fs.File

func (nilMapFS) Open(string) (fs.File, error) { panic("typed-nil filesystem was opened") }

func (stream *boundedStream) ReadDir(n int) ([]fs.DirEntry, error) {
	if stream.index == len(stream.entries) {
		return nil, io.EOF
	}
	end := stream.index + n
	if end > len(stream.entries) {
		end = len(stream.entries)
	}
	batch := stream.entries[stream.index:end]
	stream.index = end
	return batch, nil
}

func (stream *boundedStream) Close() error {
	stream.closed++
	return stream.closeErr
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

func TestDiscoverBoundedUsesOneSortedSnapshotAfterManifestRecovery(t *testing.T) {
	directory := testDirectory(t)
	stream := &boundedStream{entries: []fs.DirEntry{
		listedEntry{name: "notes.txt"}, listedEntry{name: "000003.log"},
		listedEntry{name: "MANIFEST-7"}, listedEntry{name: "CURRENT"},
	}}
	opened := false
	open := func() (storageboundeddirectorylisting.Stream, error) {
		if !reflect.DeepEqual(directory.events, []string{"open:CURRENT", "open:MANIFEST-7"}) {
			t.Fatalf("opener called before manifest recovery completed: %q", directory.events)
		}
		opened = true
		directory.events = append(directory.events, "stream-open")
		return stream, nil
	}
	got, names, err := DiscoverBounded(directory, "leveldb.BytewiseComparator", testLimits().Manifest, open, 4)
	if err != nil {
		t.Fatal(err)
	}
	wantNames := []string{"000003.log", "CURRENT", "MANIFEST-7", "notes.txt"}
	if !opened || !reflect.DeepEqual(names, wantNames) || stream.closed != 1 {
		t.Fatalf("opened=%v names=%q closed=%d", opened, names, stream.closed)
	}
	if got.Manifest.Pointer.Name != "MANIFEST-7" || len(got.Logs) != 1 || got.Logs[0].Name != "000003.log" {
		t.Fatalf("discovery=%+v", got)
	}
	// Returned names are detached from the source entries and future results.
	names[0] = "changed"
	if stream.entries[1].Name() != "000003.log" {
		t.Fatal("mutating returned names changed the stream entry")
	}
}

func TestDiscoverBoundedPreservesFailureOrderAndClosesOwnedStream(t *testing.T) {
	var nilDirectory nilMapFS
	openCalled := false
	got, names, err := DiscoverBounded(nilDirectory, "leveldb.BytewiseComparator", testLimits().Manifest, func() (storageboundeddirectorylisting.Stream, error) {
		openCalled = true
		return &boundedStream{}, nil
	}, 1)
	if err != ErrNilDirectory || openCalled || names != nil || !reflect.DeepEqual(got, Discovery{}) {
		t.Fatalf("typed nil filesystem yielded (%+v,%q,%v), opened=%v", got, names, err, openCalled)
	}

	manifestRefusal := testDirectory(t)
	manifestRefusal.MapFS["CURRENT"].Data = []byte("broken\n")
	openCalled = false
	got, names, err = DiscoverBounded(manifestRefusal, "leveldb.BytewiseComparator", testLimits().Manifest, func() (storageboundeddirectorylisting.Stream, error) {
		openCalled = true
		return &boundedStream{}, nil
	}, 1)
	if err == nil || openCalled || names != nil || manifestRefusal.listingCalls != 0 {
		t.Fatalf("manifest refusal err=%v opened=%v names=%q listings=%d", err, openCalled, names, manifestRefusal.listingCalls)
	}

	t.Run("overflow precedes malformed basename and closes", func(t *testing.T) {
		directory := testDirectory(t)
		stream := &boundedStream{entries: []fs.DirEntry{listedEntry{name: "bad/name"}}}
		got, names, err := DiscoverBounded(directory, "leveldb.BytewiseComparator", testLimits().Manifest, func() (storageboundeddirectorylisting.Stream, error) { return stream, nil }, 0)
		if err != storageboundeddirectorylisting.ErrEntryLimit || !reflect.DeepEqual(got, Discovery{}) || names != nil || stream.closed != 1 {
			t.Fatalf("DiscoverBounded=(%+v,%q,%v), closed=%d", got, names, err, stream.closed)
		}
	})
	t.Run("invalid basename after collection", func(t *testing.T) {
		directory := testDirectory(t)
		stream := &boundedStream{entries: []fs.DirEntry{listedEntry{name: "bad/name"}}}
		got, names, err := DiscoverBounded(directory, "leveldb.BytewiseComparator", testLimits().Manifest, func() (storageboundeddirectorylisting.Stream, error) { return stream, nil }, 1)
		if err != ErrInvalidEntryBasename || !reflect.DeepEqual(got, Discovery{}) || names != nil || stream.closed != 1 {
			t.Fatalf("DiscoverBounded=(%+v,%q,%v), closed=%d", got, names, err, stream.closed)
		}
	})
	t.Run("close error withholds snapshot", func(t *testing.T) {
		directory := testDirectory(t)
		closeErr := errors.New("close refused")
		stream := &boundedStream{entries: []fs.DirEntry{listedEntry{name: "CURRENT"}}, closeErr: closeErr}
		got, names, err := DiscoverBounded(directory, "leveldb.BytewiseComparator", testLimits().Manifest, func() (storageboundeddirectorylisting.Stream, error) { return stream, nil }, 1)
		if err != closeErr || !reflect.DeepEqual(got, Discovery{}) || names != nil || stream.closed != 1 {
			t.Fatalf("DiscoverBounded=(%+v,%q,%v), closed=%d", got, names, err, stream.closed)
		}
	})
}

func FuzzDiscoverBoundedNameSnapshot(f *testing.F) {
	for _, name := range []string{"notes.txt", "000003.log", "", ".", "..", "bad/name", "bad\x00name", `back\slash`} {
		f.Add(name)
	}
	f.Fuzz(func(t *testing.T, extra string) {
		if len(extra) > 4096 {
			t.Skip()
		}
		directory := testDirectory(t)
		stream := &boundedStream{entries: []fs.DirEntry{
			listedEntry{name: "CURRENT"}, listedEntry{name: "MANIFEST-7"},
			listedEntry{name: "000003.log"}, listedEntry{name: extra},
		}}
		got, names, err := DiscoverBounded(directory, "leveldb.BytewiseComparator", testLimits().Manifest, func() (storageboundeddirectorylisting.Stream, error) { return stream, nil }, 4)
		if stream.closed != 1 {
			t.Fatalf("stream close count=%d", stream.closed)
		}
		invalid := extra == "" || extra == "." || extra == ".." || strings.ContainsAny(extra, "/\x00")
		if invalid {
			if err != ErrInvalidEntryBasename || names != nil || !reflect.DeepEqual(got, Discovery{}) {
				t.Fatalf("invalid name %q yielded (%+v,%q,%v)", extra, got, names, err)
			}
			return
		}
		if err != nil {
			legacyDirectory := testDirectory(t)
			legacyDirectory.entries = []fs.DirEntry{listedEntry{name: "000003.log"}, listedEntry{name: "CURRENT"}, listedEntry{name: "MANIFEST-7"}, listedEntry{name: extra}}
			legacy, legacyErr := Discover(legacyDirectory, "leveldb.BytewiseComparator", testLimits().Manifest)
			if err != legacyErr || !reflect.DeepEqual(got, legacy) || names != nil {
				t.Fatalf("bounded=(%+v,%q,%v), legacy=(%+v,%v) for %q", got, names, err, legacy, legacyErr, extra)
			}
			return
		}
		if !sort.StringsAreSorted(names) || len(names) != 4 {
			t.Fatalf("snapshot=%q", names)
		}
		legacyDirectory := testDirectory(t)
		legacyDirectory.entries = []fs.DirEntry{listedEntry{name: "000003.log"}, listedEntry{name: "CURRENT"}, listedEntry{name: "MANIFEST-7"}, listedEntry{name: extra}}
		legacy, legacyErr := Discover(legacyDirectory, "leveldb.BytewiseComparator", testLimits().Manifest)
		if legacyErr != nil || !reflect.DeepEqual(got, legacy) {
			t.Fatalf("bounded=(%+v,%v), legacy=(%+v,%v) for %q", got, err, legacy, legacyErr, extra)
		}
	})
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

func TestDiscoverWithFileNamesPreservesFullListingAndCatalog(t *testing.T) {
	entries := []fs.DirEntry{
		listedEntry{name: "notes.txt"},
		listedEntry{name: "CURRENT"},
		listedEntry{name: "000001.log"},
		listedEntry{name: "MANIFEST-7"},
		listedEntry{name: "000003.log"},
		listedEntry{name: "000080.dbtmp"},
		listedEntry{name: "000090.ldb"},
		listedEntry{name: "notes.txt"},
	}
	wantNames := []string{"notes.txt", "CURRENT", "000001.log", "MANIFEST-7", "000003.log", "000080.dbtmp", "000090.ldb", "notes.txt"}

	directory := testDirectory(t)
	directory.entries = entries
	got, names, err := DiscoverWithFileNames(directory, "leveldb.BytewiseComparator", testLimits().Manifest)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(names, wantNames) {
		t.Fatalf("names=%q, want listing order %q", names, wantNames)
	}
	if directory.listingCalls != 1 {
		t.Fatalf("ReadDir calls=%d, want exactly one", directory.listingCalls)
	}
	if !reflect.DeepEqual(directory.events, []string{"open:CURRENT", "open:MANIFEST-7", "list:."}) {
		t.Fatalf("events=%q, want manifest reads followed by one listing", directory.events)
	}
	if len(got.Logs) != 1 || got.Logs[0].Name != "000003.log" || len(got.Tables) != 0 {
		t.Fatalf("selected catalog changed: %+v", got)
	}

	legacyDirectory := testDirectory(t)
	legacyDirectory.entries = entries
	legacy, err := Discover(legacyDirectory, "leveldb.BytewiseComparator", testLimits().Manifest)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got, legacy) {
		t.Fatalf("new API catalog=%+v, legacy catalog=%+v", got, legacy)
	}
	if legacyDirectory.listingCalls != 1 {
		t.Fatalf("legacy ReadDir calls=%d, want exactly one", legacyDirectory.listingCalls)
	}

	// Mutating the returned slice cannot change the directory entries or a
	// later call's independently detached name result.
	names[0] = "changed"
	againDirectory := testDirectory(t)
	againDirectory.entries = entries
	_, again, err := DiscoverWithFileNames(againDirectory, "leveldb.BytewiseComparator", testLimits().Manifest)
	if err != nil || !reflect.DeepEqual(again, wantNames) {
		t.Fatalf("second detached names=%q err=%v", again, err)
	}
}

func TestDiscoverWithFileNamesRefusalReturnsNoNames(t *testing.T) {
	listingErr := errors.New("listing device failure")
	t.Run("raw listing error", func(t *testing.T) {
		directory := testDirectory(t)
		directory.listingErr = listingErr
		got, names, err := DiscoverWithFileNames(directory, "leveldb.BytewiseComparator", testLimits().Manifest)
		if err != listingErr || !reflect.DeepEqual(got, Discovery{}) || names != nil || directory.listingCalls != 1 {
			t.Fatalf("DiscoverWithFileNames=(%+v,%q,%v), calls=%d", got, names, err, directory.listingCalls)
		}
	})
	for _, name := range []string{"", ".", "..", "sub/file", "bad\x00name"} {
		t.Run("invalid basename "+name, func(t *testing.T) {
			directory := testDirectory(t)
			directory.entries = []fs.DirEntry{listedEntry{name: "already-seen"}, listedEntry{name: name}}
			got, names, err := DiscoverWithFileNames(directory, "leveldb.BytewiseComparator", testLimits().Manifest)
			if err != ErrInvalidEntryBasename || !reflect.DeepEqual(got, Discovery{}) || names != nil || directory.listingCalls != 1 {
				t.Fatalf("DiscoverWithFileNames=(%+v,%q,%v), calls=%d", got, names, err, directory.listingCalls)
			}
		})
	}
	t.Run("nil entry", func(t *testing.T) {
		directory := testDirectory(t)
		directory.entries = []fs.DirEntry{nil}
		got, names, err := DiscoverWithFileNames(directory, "leveldb.BytewiseComparator", testLimits().Manifest)
		if err != ErrNilDirectoryEntry || !reflect.DeepEqual(got, Discovery{}) || names != nil {
			t.Fatalf("DiscoverWithFileNames=(%+v,%q,%v)", got, names, err)
		}
	})
	t.Run("manifest refusal before list", func(t *testing.T) {
		directory := testDirectory(t)
		directory.MapFS["CURRENT"].Data = []byte("broken\\n")
		got, names, err := DiscoverWithFileNames(directory, "leveldb.BytewiseComparator", testLimits().Manifest)
		if err == nil || !reflect.DeepEqual(got, Discovery{}) || names != nil || directory.listingCalls != 0 {
			t.Fatalf("DiscoverWithFileNames=(%+v,%q,%v), calls=%d", got, names, err, directory.listingCalls)
		}
	})
}

func TestDiscoverWithFileNamesCatalogRefusalReturnsNoNames(t *testing.T) {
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
	directory.entries = []fs.DirEntry{listedEntry{name: "000003.log"}, listedEntry{name: "foreign.txt"}}
	got, names, err := DiscoverWithFileNames(directory, "leveldb.BytewiseComparator", testLimits().Manifest)
	if err != storageleveldbtablecatalog.ErrMissingTable || !reflect.DeepEqual(got, Discovery{}) || names != nil || directory.listingCalls != 1 {
		t.Fatalf("DiscoverWithFileNames=(%+v,%q,%v), calls=%d", got, names, err, directory.listingCalls)
	}
	if !reflect.DeepEqual(directory.events, []string{"open:CURRENT", "open:MANIFEST-7", "list:."}) {
		t.Fatalf("events=%q, unexpected effects before catalog refusal", directory.events)
	}
}

func TestDiscoverWithFileNamesRejectsNilDirectoryBeforeAccess(t *testing.T) {
	var directory *observedFS
	got, names, err := DiscoverWithFileNames(directory, "leveldb.BytewiseComparator", testLimits().Manifest)
	if err != ErrNilDirectory || !reflect.DeepEqual(got, Discovery{}) || names != nil {
		t.Fatalf("DiscoverWithFileNames=(%+v,%q,%v), want zero result and nil names", got, names, err)
	}
}
