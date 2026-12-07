package storageleveldbcurrentrecovery

import (
	"bytes"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"strconv"
	"sync"
	"testing"
	"time"

	storageleveldbcurrentpointer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbmanifestopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-open"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
)

type trace struct{ events []string }

func (events *trace) add(event string) { events.events = append(events.events, event) }

type testInfo struct {
	name string
	size int64
	mode fs.FileMode
}

func (info testInfo) Name() string       { return info.name }
func (info testInfo) Size() int64        { return info.size }
func (info testInfo) Mode() fs.FileMode  { return info.mode }
func (info testInfo) ModTime() time.Time { return time.Time{} }
func (info testInfo) IsDir() bool        { return info.mode.IsDir() }
func (info testInfo) Sys() any           { return nil }

type testFile struct {
	name      string
	data      []byte
	trace     *trace
	readErr   error
	closeErr  error
	closeN    int
	readCount int
}

func (file *testFile) Stat() (fs.FileInfo, error) {
	file.trace.add("stat:" + file.name)
	return testInfo{name: file.name, size: int64(len(file.data)), mode: 0o600}, nil
}

func (file *testFile) Read([]byte) (int, error) { return 0, io.EOF }

func (file *testFile) ReadAt(destination []byte, offset int64) (int, error) {
	file.readCount++
	file.trace.add("read:" + file.name + ":" + strconv.FormatInt(offset, 10) + ":" + strconv.Itoa(len(destination)))
	if file.readErr != nil {
		return 0, file.readErr
	}
	return bytes.NewReader(file.data).ReadAt(destination, offset)
}

func (file *testFile) Close() error {
	file.closeN++
	file.trace.add("close:" + file.name)
	return file.closeErr
}

type testFS struct {
	trace    *trace
	files    map[string]*testFile
	openErrs map[string]error
}

type rootFS struct{ root *os.Root }

func (directory rootFS) Open(name string) (fs.File, error) { return directory.root.Open(name) }

func (directory *testFS) Open(name string) (fs.File, error) {
	directory.trace.add("open:" + name)
	if err := directory.openErrs[name]; err != nil {
		return nil, err
	}
	file := directory.files[name]
	if file == nil {
		return nil, fs.ErrNotExist
	}
	return file, nil
}

func newTestFS(current, manifest []byte) (*testFS, *testFile, *testFile) {
	events := &trace{}
	currentFile := &testFile{name: "CURRENT", data: current, trace: events}
	manifestFile := &testFile{name: "MANIFEST-7", data: manifest, trace: events}
	return &testFS{
		trace:    events,
		files:    map[string]*testFile{"CURRENT": currentFile, "MANIFEST-7": manifestFile},
		openErrs: make(map[string]error),
	}, currentFile, manifestFile
}

func manifestBytes(t *testing.T, edit storageleveldbversionedit.Edit) []byte {
	t.Helper()
	payload, err := storageleveldbversionedit.Encode(edit, 64, 64)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func validEdit() storageleveldbversionedit.Edit {
	return storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("leveldb.BytewiseComparator")},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 5},
	}
}

func testLimits() storageleveldbheldversionrecovery.Limits {
	return storageleveldbheldversionrecovery.Limits{MaxRecordBytes: 1024, MaxEntries: 16, MaxFieldBytes: 128}
}

func TestRecoverReadsSelectedManifestAndClosesOnce(t *testing.T) {
	manifestBytes := manifestBytes(t, validEdit())
	directory, current, manifest := newTestFS([]byte("MANIFEST-7\n"), manifestBytes)
	got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if got.Pointer.Name != "MANIFEST-7" || got.Pointer.Number != 7 || got.Snapshot.Counters.NextFileNumber != 9 || got.Snapshot.Counters.LastSequence != 5 {
		t.Fatalf("recovered=%+v", got)
	}
	if current.closeN != 1 || manifest.closeN != 1 {
		t.Fatalf("close counts CURRENT=%d MANIFEST=%d", current.closeN, manifest.closeN)
	}
	want := []string{
		"open:CURRENT", "stat:CURRENT", "read:CURRENT:0:11", "close:CURRENT",
		"open:MANIFEST-7", "stat:MANIFEST-7", "read:MANIFEST-7:0:" + strconv.Itoa(len(manifestBytes)), "close:MANIFEST-7",
	}
	if !reflect.DeepEqual(directory.trace.events, want) {
		t.Fatalf("trace=%q; want %q", directory.trace.events, want)
	}
	// The caller still owns a reusable directory after the selected descriptor closes.
	if _, err := Recover(directory, "leveldb.BytewiseComparator", testLimits()); err != nil || current.closeN != 2 || manifest.closeN != 2 {
		t.Fatalf("second recovery err=%v closes CURRENT=%d MANIFEST=%d", err, current.closeN, manifest.closeN)
	}
}

func TestRecoverKeepsCallerRootUsableAcrossDirectoryReplacement(t *testing.T) {
	parent := t.TempDir()
	directoryPath := filepath.Join(parent, "db")
	if err := os.Mkdir(directoryPath, 0o700); err != nil {
		t.Fatal(err)
	}
	manifestData := manifestBytes(t, validEdit())
	if err := os.WriteFile(filepath.Join(directoryPath, "CURRENT"), []byte("MANIFEST-7\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(directoryPath, "MANIFEST-7"), manifestData, 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(directoryPath)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	directory := rootFS{root: root}
	first, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
	if err != nil {
		t.Fatal(err)
	}
	movedPath := filepath.Join(parent, "moved-db")
	moveErr := os.Rename(directoryPath, movedPath)
	if moveErr != nil && runtime.GOOS != "windows" {
		t.Fatal(moveErr)
	}
	if moveErr == nil {
		if err := os.Mkdir(directoryPath, 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(directoryPath, "CURRENT"), []byte("bad\n"), 0o600); err != nil {
			t.Fatal(err)
		}
	}

	const readers = 8
	results := make([]storageleveldbheldversionrecovery.Recovered, readers)
	errorsSeen := make([]error, readers)
	var wait sync.WaitGroup
	for index := range readers {
		wait.Add(1)
		go func() {
			defer wait.Done()
			results[index], errorsSeen[index] = Recover(directory, "leveldb.BytewiseComparator", testLimits())
		}()
	}
	wait.Wait()
	for index, gotErr := range errorsSeen {
		if gotErr != nil || !reflect.DeepEqual(results[index], first) {
			t.Fatalf("recovery %d=(%+v,%v), want held snapshot %+v", index, results[index], gotErr, first)
		}
	}
	if moveErr != nil {
		// Windows may deny replacing a directory while os.OpenRoot holds it.
		// Keep the concurrent checks above, then require relocation to succeed
		// after releasing the handle.
		if err := root.Close(); err != nil {
			t.Fatal(err)
		}
		if err := os.Rename(directoryPath, movedPath); err != nil {
			t.Fatalf("rename after closing root: %v (while open: %v)", err, moveErr)
		}
	}
}

func TestRecoverErrorAndClosePrecedence(t *testing.T) {
	closeErr := errors.New("manifest close failed")
	t.Run("recovery error wins but close still runs", func(t *testing.T) {
		directory, current, manifest := newTestFS([]byte("MANIFEST-7\n"), manifestBytes(t, storageleveldbversionedit.Edit{}))
		manifest.closeErr = closeErr
		got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
		if err != storageleveldbversionscalars.ErrMissingNextFileNumber || !reflect.DeepEqual(got, storageleveldbheldversionrecovery.Recovered{}) {
			t.Fatalf("Recover=(%+v,%v)", got, err)
		}
		if current.closeN != 1 || manifest.closeN != 1 {
			t.Fatalf("close counts=%d/%d", current.closeN, manifest.closeN)
		}
	})
	t.Run("successful recovery with close failure returns zero", func(t *testing.T) {
		directory, current, manifest := newTestFS([]byte("MANIFEST-7\n"), manifestBytes(t, validEdit()))
		manifest.closeErr = closeErr
		got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
		if err != closeErr || !reflect.DeepEqual(got, storageleveldbheldversionrecovery.Recovered{}) {
			t.Fatalf("Recover=(%+v,%v)", got, err)
		}
		if current.closeN != 1 || manifest.closeN != 1 {
			t.Fatalf("close counts=%d/%d", current.closeN, manifest.closeN)
		}
	})
}

func TestRecoverOpenAndReadRefusals(t *testing.T) {
	openErr := errors.New("open failure")
	readErr := errors.New("manifest read failure")
	for _, test := range []struct {
		name string
		make func() (*testFS, *testFile, *testFile, error)
	}{
		{"CURRENT open", func() (*testFS, *testFile, *testFile, error) {
			d, c, m := newTestFS([]byte("MANIFEST-7\n"), manifestBytes(t, validEdit()))
			d.openErrs["CURRENT"] = openErr
			return d, c, m, openErr
		}},
		{"malformed CURRENT", func() (*testFS, *testFile, *testFile, error) {
			d, c, m := newTestFS([]byte("not a manifest\n"), manifestBytes(t, validEdit()))
			return d, c, m, storageleveldbcurrentpointer.ErrMalformed
		}},
		{"manifest open", func() (*testFS, *testFile, *testFile, error) {
			d, c, m := newTestFS([]byte("MANIFEST-7\n"), manifestBytes(t, validEdit()))
			d.openErrs["MANIFEST-7"] = openErr
			return d, c, m, openErr
		}},
		{"manifest read", func() (*testFS, *testFile, *testFile, error) {
			d, c, m := newTestFS([]byte("MANIFEST-7\n"), manifestBytes(t, validEdit()))
			m.readErr = readErr
			return d, c, m, readErr
		}},
	} {
		t.Run(test.name, func(t *testing.T) {
			directory, current, manifest, want := test.make()
			got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
			if err != want || !reflect.DeepEqual(got, storageleveldbheldversionrecovery.Recovered{}) {
				t.Fatalf("Recover=(%+v,%v), want zero/%v", got, err, want)
			}
			wantCurrentClose := 1
			if test.name == "CURRENT open" {
				wantCurrentClose = 0
			}
			if current.closeN != wantCurrentClose {
				t.Fatalf("CURRENT close count=%d, want %d", current.closeN, wantCurrentClose)
			}
			wantManifestClose := 0
			if test.name == "manifest read" {
				wantManifestClose = 1
			}
			if manifest.closeN != wantManifestClose {
				t.Fatalf("manifest close count=%d, want %d", manifest.closeN, wantManifestClose)
			}
		})
	}
	if got, err := Recover(nil, "leveldb.BytewiseComparator", testLimits()); !reflect.DeepEqual(got, storageleveldbheldversionrecovery.Recovered{}) || err != storageleveldbmanifestopen.ErrNilDirectory {
		t.Fatalf("nil directory=(%+v,%v)", got, err)
	}
}

func FuzzRecover(f *testing.F) {
	f.Add([]byte("MANIFEST-7\n"), []byte{})
	f.Add([]byte("bad\n"), []byte{0xff})
	f.Add([]byte{}, []byte{1, 2, 3})
	f.Fuzz(func(t *testing.T, current, manifest []byte) {
		if len(current) > 128 || len(manifest) > 4096 {
			t.Skip()
		}
		directory, _, selected := newTestFS(current, manifest)
		got, err := Recover(directory, "leveldb.BytewiseComparator", testLimits())
		if err != nil && !reflect.DeepEqual(got, storageleveldbheldversionrecovery.Recovered{}) {
			t.Fatalf("error leaked recovery: %+v, %v", got, err)
		}
		if selected.closeN > 1 {
			t.Fatalf("selected manifest closed %d times", selected.closeN)
		}
	})
}
