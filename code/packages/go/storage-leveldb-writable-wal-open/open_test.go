package storageleveldbwritablewalopen

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"
)

func TestOpenMethodsSnapshotAndSharedClose(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "000123.log")
	if err := os.WriteFile(path, []byte("wal"), 0600); err != nil {
		t.Fatal(err)
	}
	opened, err := Open("000123.log", 123, func(string) (fs.File, error) {
		return os.OpenFile(path, os.O_RDWR, 0)
	})
	if err != nil {
		t.Fatal(err)
	}
	if opened.Name() != "000123.log" || opened.Size() != 3 {
		t.Fatalf("admission = %q, %d", opened.Name(), opened.Size())
	}
	if _, err := opened.WriteAt([]byte("x"), 0); err != nil {
		t.Fatal(err)
	}
	if err := opened.Truncate(1); err != nil {
		t.Fatal(err)
	}
	if opened.Size() != 3 {
		t.Fatalf("size snapshot changed: %d", opened.Size())
	}
	var copy = *opened
	if err := copy.Sync(); err != nil {
		t.Fatal(err)
	}
	if err := opened.Close(); err != nil {
		t.Fatal(err)
	}
	if err := copy.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := opened.ReadAt(make([]byte, 1), 0); !errors.Is(err, fs.ErrClosed) {
		t.Fatalf("ReadAt after close = %v", err)
	}
}

func TestOpenValidationDoesNotOpen(t *testing.T) {
	for _, tc := range []struct {
		name string
		num  uint64
	}{
		{"not-a-wal", 1}, {"000123.ldb", 123}, {"000123.log", 0},
	} {
		calls := 0
		_, err := Open(tc.name, tc.num, func(string) (fs.File, error) {
			calls++
			return nil, nil
		})
		if err == nil || calls != 0 {
			t.Fatalf("Open(%q,%d) err=%v calls=%d", tc.name, tc.num, err, calls)
		}
	}
}

func TestOpenRootMissingDoesNotCreate(t *testing.T) {
	dir := t.TempDir()
	root, err := os.OpenRoot(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	_, err = OpenRoot(root, "000123.log", 123)
	if err == nil {
		t.Fatal("missing WAL unexpectedly opened")
	}
	if _, statErr := os.Stat(filepath.Join(dir, "000123.log")); !errors.Is(statErr, os.ErrNotExist) {
		t.Fatalf("missing WAL was created: %v", statErr)
	}
}

type refusalFile struct {
	closeMu sync.Mutex
	closed  int
	err     error
}

func (file *refusalFile) Stat() (fs.FileInfo, error) { return nil, file.err }
func (file *refusalFile) Read([]byte) (int, error)   { return 0, io.EOF }
func (file *refusalFile) Close() error {
	file.closeMu.Lock()
	file.closed++
	file.closeMu.Unlock()
	return nil
}

func TestOpenStatFailureClosesOnceAndReturnsFirstError(t *testing.T) {
	want := errors.New("stat failed")
	file := &refusalFile{err: want}
	_, err := Open("000123.log", 123, func(string) (fs.File, error) { return file, nil })
	if !errors.Is(err, want) || file.closed != 1 {
		t.Fatalf("err=%v close=%d", err, file.closed)
	}
}

type basicFile struct {
	info    fs.FileInfo
	statErr error
	closed  int
}

func (f *basicFile) Read([]byte) (int, error)               { return 0, io.EOF }
func (f *basicFile) Stat() (fs.FileInfo, error)             { return f.info, f.statErr }
func (f *basicFile) Close() error                           { f.closed++; return nil }
func (f *basicFile) ReadAt([]byte, int64) (int, error)      { return 0, io.EOF }
func (f *basicFile) WriteAt(p []byte, _ int64) (int, error) { return len(p), nil }
func (f *basicFile) Truncate(int64) error                   { return nil }
func (f *basicFile) Sync() error                            { return nil }

type minimalFile struct {
	info   fs.FileInfo
	closed int
}

func (f *minimalFile) Read([]byte) (int, error)   { return 0, io.EOF }
func (f *minimalFile) Stat() (fs.FileInfo, error) { return f.info, nil }
func (f *minimalFile) Close() error               { f.closed++; return nil }

type noReader struct{ minimalFile }

func (f *noReader) WriteAt(p []byte, _ int64) (int, error) { return len(p), nil }
func (f *noReader) Truncate(int64) error                   { return nil }
func (f *noReader) Sync() error                            { return nil }

type noWriter struct{ minimalFile }

func (f *noWriter) ReadAt([]byte, int64) (int, error) { return 0, io.EOF }
func (f *noWriter) Truncate(int64) error              { return nil }
func (f *noWriter) Sync() error                       { return nil }

type noTruncate struct{ minimalFile }

func (f *noTruncate) ReadAt([]byte, int64) (int, error)      { return 0, io.EOF }
func (f *noTruncate) WriteAt(p []byte, _ int64) (int, error) { return len(p), nil }
func (f *noTruncate) Sync() error                            { return nil }

type noSync struct{ minimalFile }

func (f *noSync) ReadAt([]byte, int64) (int, error)      { return 0, io.EOF }
func (f *noSync) WriteAt(p []byte, _ int64) (int, error) { return len(p), nil }
func (f *noSync) Truncate(int64) error                   { return nil }

func regularInfo(size int64) fs.FileInfo {
	return testInfo{size: size, mode: 0600}
}

type testInfo struct {
	size int64
	mode fs.FileMode
}

func (i testInfo) Name() string           { return "wal" }
func (i testInfo) Size() int64            { return i.size }
func (i testInfo) Mode() fs.FileMode      { return i.mode }
func (i testInfo) ModTime() (t time.Time) { return t }
func (i testInfo) IsDir() bool            { return i.mode.IsDir() }
func (i testInfo) Sys() any               { return nil }

func TestOpenRefusalMatrixAndTypedNil(t *testing.T) {
	var typedNil *basicFile
	if _, err := Open("000123.log", 123, func(string) (fs.File, error) { return typedNil, nil }); !errors.Is(err, ErrNilFile) {
		t.Errorf("typed nil: %v", err)
	}
	first := errors.New("open failed")
	f := &basicFile{info: regularInfo(1)}
	if _, err := Open("000123.log", 123, func(string) (fs.File, error) { return f, first }); !errors.Is(err, first) || f.closed != 1 {
		t.Errorf("object+error: %v close=%d", err, f.closed)
	}
	cases := []struct {
		name string
		file fs.File
		want error
	}{
		{"nonregular", &basicFile{info: testInfo{size: 1, mode: fs.ModeDir}}, ErrNotRegular},
		{"negative", &basicFile{info: regularInfo(-1)}, ErrNegativeFileSize},
		{"reader", &noReader{minimalFile{info: regularInfo(1)}}, ErrMissingReaderAt},
		{"writer", &noWriter{minimalFile{info: regularInfo(1)}}, ErrMissingWriterAt},
		{"truncate", &noTruncate{minimalFile{info: regularInfo(1)}}, ErrMissingTruncate},
		{"sync", &noSync{minimalFile{info: regularInfo(1)}}, ErrMissingSync},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			_, err := Open("000123.log", 123, func(string) (fs.File, error) { return tc.file, nil })
			if !errors.Is(err, tc.want) {
				t.Errorf("err=%v want %v", err, tc.want)
			}
		})
	}
}

func FuzzOpenValidation(f *testing.F) {
	f.Add("000123.log", uint64(123))
	f.Add("", uint64(0))
	f.Fuzz(func(t *testing.T, name string, number uint64) {
		_, _ = Open(name, number, func(string) (fs.File, error) { return nil, nil })
	})
}
