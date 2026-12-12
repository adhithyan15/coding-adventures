package storageleveldblivetableopen

import (
	"errors"
	"io"
	"io/fs"
	"testing"
	"time"

	storageleveldbdatafileopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-data-file-open"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
)

type observedFS struct {
	file    *observedFile
	openErr error
	opens   int
}

func (directory *observedFS) Open(name string) (fs.File, error) {
	directory.opens++
	if directory.openErr != nil {
		return nil, directory.openErr
	}
	if directory.file == nil {
		return nil, fs.ErrNotExist
	}
	return directory.file, nil
}

type observedFile struct {
	info     fs.FileInfo
	statErr  error
	closeErr error
	stats    int
	reads    int
	readAts  int
	closes   int
}

func (file *observedFile) Stat() (fs.FileInfo, error) {
	file.stats++
	if file.statErr != nil {
		return nil, file.statErr
	}
	return file.info, nil
}
func (file *observedFile) Read([]byte) (int, error)          { file.reads++; return 0, io.EOF }
func (file *observedFile) ReadAt([]byte, int64) (int, error) { file.readAts++; return 0, io.EOF }
func (file *observedFile) Close() error {
	file.closes++
	return file.closeErr
}

type fileInfo struct {
	name string
	size int64
	mode fs.FileMode
}

func (info fileInfo) Name() string       { return info.name }
func (info fileInfo) Size() int64        { return info.size }
func (info fileInfo) Mode() fs.FileMode  { return info.mode }
func (info fileInfo) ModTime() time.Time { return time.Time{} }
func (info fileInfo) IsDir() bool        { return info.mode.IsDir() }
func (info fileInfo) Sys() any           { return nil }

func newDirectory(size int64) (*observedFS, *observedFile) {
	file := &observedFile{info: fileInfo{name: "000007.ldb", size: size, mode: 0o600}}
	return &observedFS{file: file}, file
}

func binding(name string, number, size uint64) storageleveldbtablecatalog.Table {
	return storageleveldbtablecatalog.Table{Number: number, Name: name, DeclaredSize: size}
}

func TestOpenTransfersHeldFileWithoutReading(t *testing.T) {
	directory, opened := newDirectory(23)
	file, err := Open(directory, binding("000007.sst", 7, 23))
	if err != nil {
		t.Fatal(err)
	}
	if file.Name() != "000007.sst" || file.Size() != 23 {
		t.Fatalf("held name/size=%q/%d", file.Name(), file.Size())
	}
	if directory.opens != 1 || opened.stats != 1 || opened.reads != 0 || opened.readAts != 0 || opened.closes != 0 {
		t.Fatalf("effects open=%d stat=%d read=%d readAt=%d close=%d", directory.opens, opened.stats, opened.reads, opened.readAts, opened.closes)
	}
	if err := file.Close(); err != nil || opened.closes != 1 {
		t.Fatalf("Close err=%v calls=%d", err, opened.closes)
	}
}

func TestOpenMatchesZeroAndSignedExtent(t *testing.T) {
	for _, test := range []struct {
		name string
		size int64
		want uint64
	}{
		{name: "zero", size: 0, want: 0},
		{name: "signed maximum", size: int64(^uint64(0) >> 1), want: uint64(^uint64(0) >> 1)},
	} {
		t.Run(test.name, func(t *testing.T) {
			directory, opened := newDirectory(test.size)
			file, err := Open(directory, binding("000007.ldb", 7, test.want))
			if err != nil {
				t.Fatal(err)
			}
			if file.Size() != test.size || opened.closes != 0 || opened.reads != 0 || opened.readAts != 0 {
				t.Fatalf("file=%v effects=%+v", file, opened)
			}
			_ = file.Close()
		})
	}
}

func TestOpenMismatchClosesAndKeepsMismatchError(t *testing.T) {
	cleanupErr := errors.New("close failure")
	directory, opened := newDirectory(22)
	opened.closeErr = cleanupErr
	file, err := Open(directory, binding("000007.ldb", 7, 23))
	if file != nil || err != ErrDeclaredSizeMismatch || opened.closes != 1 || opened.reads != 0 || opened.readAts != 0 {
		t.Fatalf("Open=(%v,%v), effects=%+v", file, err, opened)
	}
}

func TestOpenUnsignedDeclaredExtentCannotMatchSignedFile(t *testing.T) {
	directory, opened := newDirectory(int64(^uint64(0) >> 1))
	file, err := Open(directory, binding("000007.ldb", 7, ^uint64(0)))
	if file != nil || err != ErrDeclaredSizeMismatch || opened.closes != 1 || opened.reads != 0 {
		t.Fatalf("Open=(%v,%v), effects=%+v", file, err, opened)
	}
}

func TestOpenPreservesLowerIdentityAndExtentErrors(t *testing.T) {
	t.Run("invalid binding before filesystem open", func(t *testing.T) {
		directory, _ := newDirectory(4)
		file, err := Open(directory, binding("000007.ldb", 8, 4))
		if file != nil || err != storageleveldbdatafileopen.ErrIdentityMismatch || directory.opens != 0 {
			t.Fatalf("Open=(%v,%v), opens=%d", file, err, directory.opens)
		}
	})
	t.Run("negative actual size", func(t *testing.T) {
		directory, opened := newDirectory(-1)
		file, err := Open(directory, binding("000007.ldb", 7, 0))
		if file != nil || err != storageleveldbdatafileopen.ErrNegativeFileSize || opened.closes != 1 || opened.reads != 0 {
			t.Fatalf("Open=(%v,%v), effects=%+v", file, err, opened)
		}
	})
	t.Run("open error identity", func(t *testing.T) {
		want := errors.New("device open failed")
		directory := &observedFS{openErr: want}
		file, err := Open(directory, binding("000007.ldb", 7, 0))
		if file != nil || err != want || directory.opens != 1 {
			t.Fatalf("Open=(%v,%v), opens=%d", file, err, directory.opens)
		}
	})
	t.Run("nil directory", func(t *testing.T) {
		file, err := Open(nil, binding("000007.ldb", 7, 0))
		if file != nil || err != storageleveldbdatafileopen.ErrNilDirectory {
			t.Fatalf("Open=(%v,%v)", file, err)
		}
	})
}

func FuzzDeclaredExtent(f *testing.F) {
	f.Add(uint64(0), int64(0))
	f.Add(uint64(23), int64(23))
	f.Add(uint64(24), int64(23))
	f.Add(^uint64(0), int64(^uint64(0)>>1))
	f.Fuzz(func(t *testing.T, declared uint64, actual int64) {
		directory, opened := newDirectory(actual)
		file, err := Open(directory, binding("000007.ldb", 7, declared))
		if actual < 0 {
			if file != nil || err != storageleveldbdatafileopen.ErrNegativeFileSize || opened.closes != 1 {
				t.Fatalf("negative actual: (%v,%v), closes=%d", file, err, opened.closes)
			}
			return
		}
		if uint64(actual) != declared {
			if file != nil || err != ErrDeclaredSizeMismatch || opened.closes != 1 {
				t.Fatalf("mismatch %d/%d: (%v,%v), closes=%d", declared, actual, file, err, opened.closes)
			}
			return
		}
		if err != nil || file == nil || opened.closes != 0 || opened.reads != 0 || opened.readAts != 0 {
			t.Fatalf("match %d: (%v,%v), effects=%+v", actual, file, err, opened)
		}
		_ = file.Close()
	})
}
