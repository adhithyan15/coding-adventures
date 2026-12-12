package storageleveldbdatafileopen

import (
	"errors"
	"io"
	"io/fs"
	"math"
	"os"
	"path/filepath"
	"runtime"
	"slices"
	"sync"
	"testing"
	"testing/fstest"
	"time"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
)

type testInfo struct {
	name string
	size int64
	mode fs.FileMode
}

func (info *testInfo) Name() string       { return info.name }
func (info *testInfo) Size() int64        { return info.size }
func (info *testInfo) Mode() fs.FileMode  { return info.mode }
func (info *testInfo) ModTime() time.Time { return time.Time{} }
func (info *testInfo) IsDir() bool        { return info.mode.IsDir() }
func (info *testInfo) Sys() any           { return nil }

type testFile struct {
	mu         sync.Mutex
	info       fs.FileInfo
	statErr    error
	closeErr   error
	statCalls  int
	readCalls  int
	closeCalls int
	readAtFunc func([]byte, int64) (int, error)
}

func (file *testFile) Read([]byte) (int, error) { return 0, io.EOF }
func (file *testFile) Stat() (fs.FileInfo, error) {
	file.mu.Lock()
	defer file.mu.Unlock()
	file.statCalls++
	return file.info, file.statErr
}
func (file *testFile) Close() error {
	file.mu.Lock()
	defer file.mu.Unlock()
	file.closeCalls++
	return file.closeErr
}
func (file *testFile) ReadAt(destination []byte, offset int64) (int, error) {
	file.mu.Lock()
	file.readCalls++
	read := file.readAtFunc
	file.mu.Unlock()
	if read != nil {
		return read(destination, offset)
	}
	return copy(destination, []byte("contents")), nil
}
func (file *testFile) counts() (stat, read, close int) {
	file.mu.Lock()
	defer file.mu.Unlock()
	return file.statCalls, file.readCalls, file.closeCalls
}

type noReaderFile struct{ file *testFile }

func (file *noReaderFile) Read(destination []byte) (int, error) { return file.file.Read(destination) }
func (file *noReaderFile) Stat() (fs.FileInfo, error)           { return file.file.Stat() }
func (file *noReaderFile) Close() error                         { return file.file.Close() }

type testFS struct {
	mu       sync.Mutex
	file     fs.File
	openErr  error
	opened   []string
	openCall int
}

func (filesystem *testFS) Open(name string) (fs.File, error) {
	filesystem.mu.Lock()
	defer filesystem.mu.Unlock()
	filesystem.opened = append(filesystem.opened, name)
	filesystem.openCall++
	return filesystem.file, filesystem.openErr
}
func (filesystem *testFS) openState() (int, []string) {
	filesystem.mu.Lock()
	defer filesystem.mu.Unlock()
	return filesystem.openCall, slices.Clone(filesystem.opened)
}

func regularFile(size int64) *testFile {
	return &testFile{info: &testInfo{name: "data", size: size, mode: 0o600}}
}

func TestOpenAliasesUseExactNameAndDoNotReadDuringOpen(t *testing.T) {
	for _, test := range []struct {
		name   string
		kind   storageleveldbfilename.Kind
		number uint64
	}{
		{"000042.log", storageleveldbfilename.Log, 42},
		{"42.log", storageleveldbfilename.Log, 42},
		{"000042.ldb", storageleveldbfilename.Table, 42},
		{"42.sst", storageleveldbfilename.Table, 42},
		{"18446744073709551615.log", storageleveldbfilename.Log, math.MaxUint64},
	} {
		t.Run(test.name, func(t *testing.T) {
			underlying := regularFile(9)
			filesystem := &testFS{file: underlying}
			file, err := Open(filesystem, test.name, test.kind, test.number)
			if err != nil {
				t.Fatal(err)
			}
			if file.Name() != test.name || file.Size() != 9 {
				t.Fatalf("metadata = %q/%d", file.Name(), file.Size())
			}
			opens, names := filesystem.openState()
			if opens != 1 || !slices.Equal(names, []string{test.name}) {
				t.Fatalf("Open trace = %d/%#v", opens, names)
			}
			stats, reads, _ := underlying.counts()
			if stats != 1 || reads != 0 {
				t.Fatalf("Open calls = Stat %d, ReadAt %d; want 1, 0", stats, reads)
			}
			if _, err := file.ReadAt(make([]byte, 1), 0); err != nil {
				t.Fatal(err)
			}
			if err := file.Close(); err != nil {
				t.Fatal(err)
			}
		})
	}
}

func TestOpenRefusesIdentityBeforeUsingDirectory(t *testing.T) {
	var nilDirectory *testFS
	if file, err := Open(nilDirectory, "bad", storageleveldbfilename.Log, 1); file != nil || err != ErrNilDirectory {
		t.Fatalf("nil directory Open() = %#v, %v", file, err)
	}
	filesystem := &testFS{file: regularFile(1)}
	for _, test := range []struct {
		name   string
		kind   storageleveldbfilename.Kind
		number uint64
		want   error
	}{
		{"bad", storageleveldbfilename.Log, 1, storageleveldbfilename.ErrInvalidName},
		{"1.log", storageleveldbfilename.Table, 1, ErrIdentityMismatch},
		{"1.log", storageleveldbfilename.Log, 2, ErrIdentityMismatch},
		{"0.log", storageleveldbfilename.Log, 0, ErrIdentityMismatch},
		{"CURRENT", storageleveldbfilename.Current, 0, ErrIdentityMismatch},
	} {
		file, err := Open(filesystem, test.name, test.kind, test.number)
		if file != nil || err != test.want {
			t.Errorf("Open(%q,%d,%d) = %#v, %v; want nil, %v", test.name, test.kind, test.number, file, err, test.want)
		}
	}
	if opens, _ := filesystem.openState(); opens != 0 {
		t.Fatalf("invalid identity reached directory Open %d times", opens)
	}
}

func TestOpenPreservesOpenAndStatFailures(t *testing.T) {
	openFailure := errors.New("open failure")
	filesystem := &testFS{openErr: openFailure, file: regularFile(1)}
	if file, err := Open(filesystem, "1.log", storageleveldbfilename.Log, 1); file != nil || err != openFailure {
		t.Fatalf("open refusal = %#v, %v", file, err)
	}
	if _, _, closed := filesystem.file.(*testFile).counts(); closed != 1 {
		t.Fatalf("file returned with Open error closed %d times", closed)
	}
	filesystem = &testFS{openErr: openFailure}
	if file, err := Open(filesystem, "1.log", storageleveldbfilename.Log, 1); file != nil || err != openFailure {
		t.Fatalf("nil file plus Open error = %#v, %v", file, err)
	}

	statFailure := errors.New("stat failure")
	closeFailure := errors.New("close failure")
	statFile := regularFile(1)
	statFile.statErr = statFailure
	statFile.closeErr = closeFailure
	filesystem = &testFS{file: statFile}
	if file, err := Open(filesystem, "1.log", storageleveldbfilename.Log, 1); file != nil || err != statFailure {
		t.Fatalf("Stat refusal = %#v, %v; want first error", file, err)
	}
	stats, reads, closes := statFile.counts()
	if stats != 1 || reads != 0 || closes != 1 {
		t.Fatalf("Stat failure calls = %d/%d/%d", stats, reads, closes)
	}
}

func TestOpenChecksInfoModeReaderAtAndSizeInOrder(t *testing.T) {
	tests := []struct {
		name string
		file fs.File
		base *testFile
		want error
	}{
		{"nil file info", regularFile(1), nil, ErrNilFileInfo},
		{"not regular first", &noReaderFile{file: &testFile{info: &testInfo{name: "dir", mode: fs.ModeDir}}}, nil, ErrNotRegular},
		{"missing ReaderAt", &noReaderFile{file: regularFile(1)}, nil, ErrMissingReaderAt},
		{"negative size", regularFile(-1), nil, ErrNegativeFileSize},
	}
	for index := range tests {
		if file, ok := tests[index].file.(*testFile); ok {
			tests[index].base = file
		} else {
			tests[index].base = tests[index].file.(*noReaderFile).file
		}
	}
	tests[0].base.info = nil
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			file, err := Open(&testFS{file: test.file}, "1.log", storageleveldbfilename.Log, 1)
			if file != nil || err != test.want {
				t.Fatalf("Open() = %#v, %v; want nil, %v", file, err, test.want)
			}
			_, _, closed := test.base.counts()
			if closed != 1 {
				t.Fatalf("acquired file Close count = %d, want 1", closed)
			}
		})
	}
}

func TestNilAndZeroFileValues(t *testing.T) {
	var nilFile *File
	var zero File
	for _, file := range []*File{nilFile, &zero} {
		if file.Name() != "" || file.Size() != 0 {
			t.Fatalf("empty metadata = %q/%d", file.Name(), file.Size())
		}
		if count, err := file.ReadAt(nil, 0); count != 0 || err != fs.ErrClosed {
			t.Fatalf("empty ReadAt() = %d, %v", count, err)
		}
		if err := file.Close(); err != nil {
			t.Fatalf("empty Close() = %v", err)
		}
	}
}

func TestNilMapFilesystemRemainsUsable(t *testing.T) {
	var empty fstest.MapFS
	file, err := Open(empty, "1.log", storageleveldbfilename.Log, 1)
	if file != nil || !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("nil MapFS Open() = %#v, %v; want underlying not-exist", file, err)
	}
}

func TestTypedNilFileAndFileInfoAreRefusedAndClosed(t *testing.T) {
	var nilFile *testFile
	if file, err := Open(&testFS{file: nilFile}, "1.log", storageleveldbfilename.Log, 1); file != nil || err != ErrNilFile {
		t.Fatalf("typed nil file = %#v, %v", file, err)
	}

	underlying := regularFile(1)
	var nilInfo *testInfo
	underlying.info = nilInfo
	if file, err := Open(&testFS{file: underlying}, "1.log", storageleveldbfilename.Log, 1); file != nil || err != ErrNilFileInfo {
		t.Fatalf("typed nil info = %#v, %v", file, err)
	}
	_, _, closes := underlying.counts()
	if closes != 1 {
		t.Fatalf("typed nil info close count = %d", closes)
	}
}

func TestCopiesShareCloseAndFirstCloseResult(t *testing.T) {
	closeFailure := errors.New("close result")
	underlying := regularFile(5)
	underlying.closeErr = closeFailure
	file, err := Open(&testFS{file: underlying}, "5.sst", storageleveldbfilename.Table, 5)
	if err != nil {
		t.Fatal(err)
	}
	copyOfFile := *file
	const callers = 16
	var group sync.WaitGroup
	errorsSeen := make(chan error, callers)
	for index := 0; index < callers; index++ {
		group.Add(1)
		go func(index int) {
			defer group.Done()
			if index%2 == 0 {
				errorsSeen <- file.Close()
			} else {
				errorsSeen <- copyOfFile.Close()
			}
		}(index)
	}
	group.Wait()
	close(errorsSeen)
	for result := range errorsSeen {
		if result != closeFailure {
			t.Fatalf("Close() = %v; want original close result", result)
		}
	}
	_, _, closes := underlying.counts()
	if closes != 1 {
		t.Fatalf("underlying Close called %d times", closes)
	}
	if count, err := copyOfFile.ReadAt(make([]byte, 1), 0); count != 0 || err != fs.ErrClosed {
		t.Fatalf("read after shared close = %d, %v", count, err)
	}
	if file.Name() != "5.sst" || file.Size() != 5 {
		t.Fatalf("metadata lost after Close: %q/%d", file.Name(), file.Size())
	}
}

func TestCloseWaitsForActiveReadAndRejectsFollowingReads(t *testing.T) {
	entered := make(chan struct{})
	release := make(chan struct{})
	underlying := regularFile(1)
	underlying.readAtFunc = func(destination []byte, _ int64) (int, error) {
		close(entered)
		<-release
		return len(destination), nil
	}
	file, err := Open(&testFS{file: underlying}, "1.log", storageleveldbfilename.Log, 1)
	if err != nil {
		t.Fatal(err)
	}
	readResult := make(chan error, 1)
	go func() {
		_, readErr := file.ReadAt(make([]byte, 1), 0)
		readResult <- readErr
	}()
	<-entered

	closeResult := make(chan error, 1)
	go func() { closeResult <- file.Close() }()
	// A queued writer makes TryRLock fail while the first reader is still held.
	deadline := time.Now().Add(time.Second)
	for {
		if !file.state.mu.TryRLock() {
			break
		}
		file.state.mu.RUnlock()
		if time.Now().After(deadline) {
			close(release)
			t.Fatal("Close did not queue behind the active read")
		}
		time.Sleep(time.Millisecond)
	}
	_, _, closes := underlying.counts()
	if closes != 0 {
		t.Fatalf("Close reached underlying file before read finished: %d", closes)
	}
	secondRead := make(chan error, 1)
	go func() {
		_, readErr := file.ReadAt(make([]byte, 1), 0)
		secondRead <- readErr
	}()
	close(release)
	if err := <-readResult; err != nil {
		t.Fatal(err)
	}
	if err := <-closeResult; err != nil {
		t.Fatal(err)
	}
	if err := <-secondRead; err != fs.ErrClosed {
		t.Fatalf("read concurrent with Close = %v; want fs.ErrClosed", err)
	}
	_, reads, closes := underlying.counts()
	if reads != 1 || closes != 1 {
		t.Fatalf("underlying effects = ReadAt %d, Close %d", reads, closes)
	}
}

func TestReadAtSupportsConcurrentIndependentRequests(t *testing.T) {
	const readers = 24
	started := make(chan struct{}, readers)
	release := make(chan struct{})
	underlying := regularFile(8)
	underlying.readAtFunc = func(destination []byte, _ int64) (int, error) {
		started <- struct{}{}
		<-release
		return copy(destination, []byte("ok")), nil
	}
	file, err := Open(&testFS{file: underlying}, "8.log", storageleveldbfilename.Log, 8)
	if err != nil {
		t.Fatal(err)
	}
	var group sync.WaitGroup
	for index := 0; index < readers; index++ {
		group.Add(1)
		go func() {
			defer group.Done()
			buffer := make([]byte, 2)
			count, readErr := file.ReadAt(buffer, 0)
			if readErr != nil || count != 2 || string(buffer) != "ok" {
				t.Errorf("ReadAt() = %d, %q, %v", count, buffer, readErr)
			}
		}()
	}
	for range readers {
		<-started
	}
	close(release)
	group.Wait()
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestRecoveredReaderPanicDoesNotStrandClose(t *testing.T) {
	underlying := regularFile(1)
	underlying.readAtFunc = func([]byte, int64) (int, error) { panic("injected reader panic") }
	file, err := Open(&testFS{file: underlying}, "1.log", storageleveldbfilename.Log, 1)
	if err != nil {
		t.Fatal(err)
	}
	func() {
		defer func() {
			if recover() == nil {
				t.Fatal("ReadAt did not panic")
			}
		}()
		_, _ = file.ReadAt(make([]byte, 1), 0)
	}()
	closed := make(chan error, 1)
	go func() { closed <- file.Close() }()
	select {
	case err := <-closed:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(time.Second):
		t.Fatal("Close remained blocked after recovered ReaderAt panic")
	}
}

func TestOpenHoldsSelectedFileAfterDirectoryRenameAndReplacement(t *testing.T) {
	parent := t.TempDir()
	directory := filepath.Join(parent, "db")
	if err := os.Mkdir(directory, 0o700); err != nil {
		t.Fatal(err)
	}
	name := "000042.sst"
	original := []byte("original-table")
	if err := os.WriteFile(filepath.Join(directory, name), original, 0o600); err != nil {
		t.Fatal(err)
	}
	file, err := Open(os.DirFS(directory), name, storageleveldbfilename.Table, 42)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	moved := filepath.Join(parent, "moved-db")
	moveErr := os.Rename(directory, moved)
	if moveErr != nil && runtime.GOOS != "windows" {
		t.Fatal(moveErr)
	}
	if moveErr == nil {
		if err := os.Mkdir(directory, 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(directory, name), []byte("replacement"), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	got := make([]byte, len(original))
	if _, err := file.ReadAt(got, 0); err != nil {
		t.Fatal(err)
	}
	if string(got) != string(original) {
		t.Fatalf("held file bytes = %q, want %q", got, original)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	if moveErr != nil {
		// Windows may deny the live rename while the selected file is open;
		// releasing it must make the same directory relocation succeed.
		if err := os.Rename(directory, moved); err != nil {
			t.Fatalf("rename after closing file: %v (while open: %v)", err, moveErr)
		}
	}
}

func FuzzOpenIdentity(f *testing.F) {
	for _, seed := range []struct {
		name string
		kind uint8
		num  uint64
	}{
		{"000001.log", uint8(storageleveldbfilename.Log), 1},
		{"1.sst", uint8(storageleveldbfilename.Table), 1},
		{"CURRENT", uint8(storageleveldbfilename.Current), 0},
		{"bad", uint8(storageleveldbfilename.Log), 1},
	} {
		f.Add(seed.name, seed.kind, seed.num)
	}
	f.Fuzz(func(t *testing.T, name string, kindByte uint8, number uint64) {
		kind := storageleveldbfilename.Kind(kindByte)
		underlying := regularFile(0)
		filesystem := &testFS{file: underlying}
		file, err := Open(filesystem, name, kind, number)
		parsed, parseErr := storageleveldbfilename.Parse(name)
		opens, _ := filesystem.openState()
		valid := parseErr == nil && number > 0 &&
			(kind == storageleveldbfilename.Log || kind == storageleveldbfilename.Table) &&
			parsed.Kind == kind && parsed.Number == number
		if !valid {
			if file != nil || opens != 0 {
				t.Fatalf("invalid identity reached file: result %#v, opens %d", file, opens)
			}
			if parseErr != nil {
				if err != parseErr {
					t.Fatalf("parse refusal = %v, want exact %v", err, parseErr)
				}
			} else if err != ErrIdentityMismatch {
				t.Fatalf("identity refusal = %v, want ErrIdentityMismatch", err)
			}
			return
		}
		if err != nil || file == nil || opens != 1 || file.Name() != name {
			t.Fatalf("valid identity Open() = %#v, %v, opens %d", file, err, opens)
		}
		if err := file.Close(); err != nil {
			t.Fatal(err)
		}
	})
}

func TestReadAtPreservesUnderlyingError(t *testing.T) {
	readFailure := errors.New("ReaderAt failure")
	underlying := regularFile(1)
	underlying.readAtFunc = func([]byte, int64) (int, error) { return 0, readFailure }
	file, err := Open(&testFS{file: underlying}, "1.log", storageleveldbfilename.Log, 1)
	if err != nil {
		t.Fatal(err)
	}
	if count, err := file.ReadAt(make([]byte, 1), 0); count != 0 || err != readFailure {
		t.Fatalf("ReadAt() = %d, %v; want exact ReaderAt failure", count, err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
}

var _ fs.FS = (*testFS)(nil)
var _ fs.File = (*testFile)(nil)
var _ io.ReaderAt = (*testFile)(nil)
var _ fs.File = (*noReaderFile)(nil)
