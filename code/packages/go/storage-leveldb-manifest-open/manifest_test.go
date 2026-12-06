package storageleveldbmanifestopen

import (
	"bytes"
	"encoding/binary"
	"errors"
	"hash/crc32"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	storageleveldbmanifestreplay "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-replay"
)

type traceLog struct {
	mu     sync.Mutex
	events []string
}

func (log *traceLog) add(event string) {
	if log == nil {
		return
	}
	log.mu.Lock()
	log.events = append(log.events, event)
	log.mu.Unlock()
}

func (log *traceLog) snapshot() []string {
	log.mu.Lock()
	defer log.mu.Unlock()
	return append([]string(nil), log.events...)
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

type fakeFile struct {
	mu        sync.Mutex
	name      string
	data      []byte
	info      fs.FileInfo
	statErr   error
	readErr   error
	readCount int
	closeErr  error
	closeCnt  int
	trace     *traceLog
}

func newFakeFile(name string, data []byte, mode fs.FileMode, trace *traceLog) *fakeFile {
	return &fakeFile{name: name, data: data, info: fileInfo{name: name, size: int64(len(data)), mode: mode}, trace: trace}
}

func (file *fakeFile) Stat() (fs.FileInfo, error) {
	file.trace.add("stat:" + file.name)
	return file.info, file.statErr
}

func (file *fakeFile) Read(destination []byte) (int, error) { return 0, io.EOF }

func (file *fakeFile) ReadAt(destination []byte, offset int64) (int, error) {
	file.mu.Lock()
	file.readCount++
	file.mu.Unlock()
	file.trace.add("read:" + file.name + ":" + strconv.FormatInt(offset, 10) + ":" + strconv.Itoa(len(destination)))
	if file.readErr != nil {
		return 0, file.readErr
	}
	return bytes.NewReader(file.data).ReadAt(destination, offset)
}

func (file *fakeFile) Close() error {
	file.mu.Lock()
	file.closeCnt++
	file.mu.Unlock()
	file.trace.add("close:" + file.name)
	return file.closeErr
}

type withoutReaderAt struct{ fs.File }

type fakeFS struct {
	trace    *traceLog
	files    map[string]fs.File
	openErrs map[string]error
}

type rootFS struct{ root *os.Root }

func (directory rootFS) Open(name string) (fs.File, error) {
	return directory.root.Open(name)
}

func (directory *fakeFS) Open(name string) (fs.File, error) {
	directory.trace.add("open:" + name)
	if err := directory.openErrs[name]; err != nil {
		return nil, err
	}
	file, ok := directory.files[name]
	if !ok {
		return nil, fs.ErrNotExist
	}
	return file, nil
}

func newFakeFS(trace *traceLog, files map[string]fs.File) *fakeFS {
	return &fakeFS{trace: trace, files: files, openErrs: make(map[string]error)}
}

func regularMode() fs.FileMode { return 0o600 }

func TestOpenUsesExactTraceAndComposesWithManifestReplay(t *testing.T) {
	trace := &traceLog{}
	current := newFakeFile("CURRENT", []byte("MANIFEST-0000001\n"), regularMode(), trace)
	selectedBytes := rawManifestLog()
	selected := newFakeFile("MANIFEST-0000001", selectedBytes, regularMode(), trace)
	alias := newFakeFile("MANIFEST-000001", []byte("wrong alias"), regularMode(), trace)
	directory := newFakeFS(trace, map[string]fs.File{
		"CURRENT":          current,
		"MANIFEST-0000001": selected,
		"MANIFEST-000001":  alias,
	})
	manifest, err := Open(directory)
	if err != nil {
		t.Fatal(err)
	}
	wantTrace := []string{
		"open:CURRENT", "stat:CURRENT", "read:CURRENT:0:17", "close:CURRENT",
		"open:MANIFEST-0000001", "stat:MANIFEST-0000001",
	}
	if got := trace.snapshot(); !reflect.DeepEqual(got, wantTrace) {
		t.Fatalf("Open trace = %#v; want %#v", got, wantTrace)
	}
	if manifest.Pointer().Name != "MANIFEST-0000001" || manifest.Pointer().Number != 1 || manifest.Size() != int64(len(selectedBytes)) {
		t.Fatalf("manifest metadata pointer=%#v size=%d", manifest.Pointer(), manifest.Size())
	}
	payload := make([]byte, len(selectedBytes))
	if count, err := manifest.ReadAt(payload, 0); err != nil || count != len(selectedBytes) || !bytes.Equal(payload, selectedBytes) {
		t.Fatalf("ReadAt = %d, %v", count, err)
	}
	reader, err := storageleveldbmanifestreplay.New(manifest, manifest.Size(), 1024, 8, 1024)
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	if err != nil || !ok || record.Offset != 0 || !record.Edit.LastSequence.Present || record.Edit.LastSequence.Value != 17 {
		t.Fatalf("manifest replay = %#v, %t, %v", record, ok, err)
	}
	if err := manifest.Close(); err != nil {
		t.Fatal(err)
	}
	if selected.closeCnt != 1 || current.closeCnt != 1 || alias.closeCnt != 0 {
		t.Fatalf("close counts current=%d selected=%d alias=%d", current.closeCnt, selected.closeCnt, alias.closeCnt)
	}
}

func TestOpenPreservesPrimaryErrorsAndClosesExactlyOnce(t *testing.T) {
	primary := errors.New("stat failure")
	cleanup := errors.New("close failure")
	for _, test := range []struct {
		name      string
		file      *fakeFile
		want      error
		wantOpens int
	}{
		{"current stat over close", func() *fakeFile {
			f := newFakeFile("CURRENT", nil, regularMode(), nil)
			f.statErr = primary
			f.closeErr = cleanup
			return f
		}(), primary, 1},
		{"current close after successful pointer", func() *fakeFile {
			f := newFakeFile("CURRENT", []byte("MANIFEST-1\n"), regularMode(), nil)
			f.closeErr = cleanup
			return f
		}(), cleanup, 1},
		{"manifest stat over close", func() *fakeFile {
			f := newFakeFile("MANIFEST-1", nil, regularMode(), nil)
			f.statErr = primary
			f.closeErr = cleanup
			return f
		}(), primary, 2},
	} {
		t.Run(test.name, func(t *testing.T) {
			trace := &traceLog{}
			if test.file.name == "CURRENT" {
				test.file.trace = trace
			} else {
				test.file.trace = trace
			}
			current := test.file
			files := map[string]fs.File{"CURRENT": current}
			if test.name == "manifest stat over close" {
				current = newFakeFile("CURRENT", []byte("MANIFEST-1\n"), regularMode(), trace)
				files["CURRENT"] = current
				files["MANIFEST-1"] = test.file
			}
			directory := newFakeFS(trace, files)
			manifest, err := Open(directory)
			if err != test.want || manifest != nil {
				t.Fatalf("Open = %#v, %v; want nil and %v", manifest, err, test.want)
			}
			if test.file.closeCnt != 1 {
				t.Fatalf("file closed %d times", test.file.closeCnt)
			}
			openCount := 0
			for _, event := range trace.snapshot() {
				if strings.HasPrefix(event, "open:") {
					openCount++
				}
			}
			if openCount != test.wantOpens {
				t.Fatalf("open count = %d; trace %#v", openCount, trace.snapshot())
			}
		})
	}
}

func TestOpenCurrentRefusalOrderAndOperationErrors(t *testing.T) {
	primary := errors.New("read failure")
	cleanup := errors.New("close failure")
	for _, test := range []struct {
		name  string
		file  fs.File
		open  error
		want  error
		trace []string
	}{
		{"CURRENT nonregular", newFakeFile("CURRENT", nil, fs.ModeDir|0o700, nil), nil, ErrCurrentNotRegular, []string{"open:CURRENT", "stat:CURRENT", "close:CURRENT"}},
		{"CURRENT missing ReaderAt", withoutReaderAt{File: newFakeFile("CURRENT", nil, regularMode(), nil)}, nil, ErrCurrentMissingReaderAt, []string{"open:CURRENT", "stat:CURRENT", "close:CURRENT"}},
		{"CURRENT read beats close", func() fs.File {
			file := newFakeFile("CURRENT", []byte("MANIFEST-1\n"), regularMode(), nil)
			file.readErr = primary
			file.closeErr = cleanup
			return file
		}(), nil, primary, []string{"open:CURRENT", "stat:CURRENT", "read:CURRENT:0:11", "close:CURRENT"}},
		{"CURRENT open error", nil, primary, primary, []string{"open:CURRENT"}},
	} {
		t.Run(test.name, func(t *testing.T) {
			trace := &traceLog{}
			file := test.file
			switch typed := file.(type) {
			case *fakeFile:
				typed.trace = trace
			case withoutReaderAt:
				if base, ok := typed.File.(*fakeFile); ok {
					base.trace = trace
				}
			}
			directory := newFakeFS(trace, map[string]fs.File{"CURRENT": file})
			if test.open != nil {
				directory.openErrs["CURRENT"] = test.open
			}
			manifest, err := Open(directory)
			if err != test.want || manifest != nil {
				t.Fatalf("Open = %#v, %v; want nil and %v", manifest, err, test.want)
			}
			if got := trace.snapshot(); !reflect.DeepEqual(got, test.trace) {
				t.Fatalf("trace = %#v; want %#v", got, test.trace)
			}
		})
	}
}

func TestOpenManifestOpenErrorStopsAfterCurrentClose(t *testing.T) {
	openError := errors.New("manifest open failed")
	trace := &traceLog{}
	current := newFakeFile("CURRENT", []byte("MANIFEST-1\n"), regularMode(), trace)
	directory := newFakeFS(trace, map[string]fs.File{"CURRENT": current})
	directory.openErrs["MANIFEST-1"] = openError
	if manifest, err := Open(directory); manifest != nil || err != openError {
		t.Fatalf("Open = %#v, %v", manifest, err)
	}
	want := []string{"open:CURRENT", "stat:CURRENT", "read:CURRENT:0:11", "close:CURRENT", "open:MANIFEST-1"}
	if got := trace.snapshot(); !reflect.DeepEqual(got, want) {
		t.Fatalf("trace = %#v; want %#v", got, want)
	}
}

func TestOpenRefusalTypesCloseManifestAndReturnNil(t *testing.T) {
	currentBytes := []byte("MANIFEST-1\n")
	for _, test := range []struct {
		name string
		file fs.File
		want error
	}{
		{"manifest nonregular", func() fs.File { f := newFakeFile("MANIFEST-1", nil, fs.ModeDir|0o700, nil); return f }(), ErrManifestNotRegular},
		{"manifest no ReaderAt", func() fs.File {
			f := newFakeFile("MANIFEST-1", nil, regularMode(), nil)
			return withoutReaderAt{File: f}
		}(), ErrManifestMissingReaderAt},
		{"negative manifest size", func() fs.File {
			f := newFakeFile("MANIFEST-1", nil, regularMode(), nil)
			f.info = fileInfo{name: f.name, size: -1, mode: regularMode()}
			return f
		}(), ErrNegativeManifestSize},
	} {
		t.Run(test.name, func(t *testing.T) {
			trace := &traceLog{}
			current := newFakeFile("CURRENT", currentBytes, regularMode(), trace)
			file, ok := test.file.(*fakeFile)
			if ok {
				file.trace = trace
			}
			directory := newFakeFS(trace, map[string]fs.File{"CURRENT": current, "MANIFEST-1": test.file})
			manifest, err := Open(directory)
			if err != test.want || manifest != nil {
				t.Fatalf("Open = %#v, %v; want nil and %v", manifest, err, test.want)
			}
			if current.closeCnt != 1 {
				t.Fatalf("CURRENT close count = %d", current.closeCnt)
			}
			if wrapped, ok := test.file.(withoutReaderAt); ok {
				file, _ = wrapped.File.(*fakeFile)
			}
			if file != nil && file.closeCnt != 1 {
				t.Fatalf("manifest close count = %d", file.closeCnt)
			}
		})
	}
	if manifest, err := Open(nil); manifest != nil || err != ErrNilDirectory {
		t.Fatalf("Open(nil) = %#v, %v", manifest, err)
	}
}

func TestManifestCopiesShareCloseAndClosedReadIsRejected(t *testing.T) {
	trace := &traceLog{}
	current := newFakeFile("CURRENT", []byte("MANIFEST-1\n"), regularMode(), trace)
	manifestFile := newFakeFile("MANIFEST-1", []byte("held bytes"), regularMode(), trace)
	manifest, err := Open(newFakeFS(trace, map[string]fs.File{"CURRENT": current, "MANIFEST-1": manifestFile}))
	if err != nil {
		t.Fatal(err)
	}
	copyOfManifest := *manifest
	closeErr := errors.New("release failure")
	manifestFile.closeErr = closeErr
	if err := copyOfManifest.Close(); err != closeErr {
		t.Fatalf("first Close = %v", err)
	}
	if err := manifest.Close(); err != closeErr || manifestFile.closeCnt != 1 {
		t.Fatalf("repeated Close = %v; close calls=%d", err, manifestFile.closeCnt)
	}
	if manifest.Pointer().Name != "MANIFEST-1" || manifest.Size() != int64(len("held bytes")) {
		t.Fatal("metadata changed after close")
	}
	if count, err := manifest.ReadAt(make([]byte, 1), 0); count != 0 || err != fs.ErrClosed {
		t.Fatalf("closed ReadAt = %d, %v", count, err)
	}
	var zero *Manifest
	if err := zero.Close(); err != nil {
		t.Fatalf("nil Close = %v", err)
	}
	if count, err := zero.ReadAt(nil, 0); count != 0 || err != fs.ErrClosed {
		t.Fatalf("nil ReadAt = %d, %v", count, err)
	}
}

func TestOpenRealRootKeepsSelectedIdentityAfterPointerAndDirectoryMove(t *testing.T) {
	parent := t.TempDir()
	directoryPath := filepath.Join(parent, "database")
	if err := os.Mkdir(directoryPath, 0o700); err != nil {
		t.Fatal(err)
	}
	selected := rawManifestLog()
	if err := os.WriteFile(filepath.Join(directoryPath, "CURRENT"), []byte("MANIFEST-0000001\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(directoryPath, "MANIFEST-0000001"), selected, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(directoryPath, "MANIFEST-1"), []byte("alias bytes"), 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(directoryPath)
	if err != nil {
		t.Fatal(err)
	}
	manifest, err := Open(rootFS{root: root})
	if err != nil {
		_ = root.Close()
		t.Fatal(err)
	}
	defer func() { _ = manifest.Close() }()
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(directoryPath, "CURRENT"), []byte("MANIFEST-1\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	moved := filepath.Join(parent, "database-moved")
	moveErr := os.Rename(directoryPath, moved)
	if moveErr != nil && (runtime.GOOS != "windows" || !errors.Is(moveErr, fs.ErrPermission)) {
		t.Fatal(moveErr)
	}
	got := make([]byte, len(selected))
	if count, err := manifest.ReadAt(got, 0); err != nil || count != len(selected) || !bytes.Equal(got, selected) {
		t.Fatalf("held file identity read = %d, %v", count, err)
	}
	if err := manifest.Close(); err != nil {
		t.Fatal(err)
	}
	// Windows can deny moving a directory while a child file is open.
	// Require the same move to work after releasing the selected manifest.
	if moveErr != nil {
		if err := os.Rename(directoryPath, moved); err != nil {
			t.Fatalf("rename after closing manifest: %v (while open: %v)", err, moveErr)
		}
	}
}

func TestManifestConcurrentReadAtBeforeClose(t *testing.T) {
	content := bytes.Repeat([]byte("x"), 4096)
	directoryPath := t.TempDir()
	if err := os.WriteFile(filepath.Join(directoryPath, "CURRENT"), []byte("MANIFEST-1\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(directoryPath, "MANIFEST-1"), content, 0o600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(directoryPath)
	if err != nil {
		t.Fatal(err)
	}
	manifest, err := Open(rootFS{root: root})
	if err != nil {
		t.Fatal(err)
	}
	var wait sync.WaitGroup
	for range 24 {
		wait.Add(1)
		go func() {
			defer wait.Done()
			buffer := make([]byte, len(content))
			if count, err := manifest.ReadAt(buffer, 0); err != nil || count != len(content) || !bytes.Equal(buffer, content) {
				t.Errorf("parallel ReadAt = %d, %v", count, err)
			}
		}()
	}
	wait.Wait()
	if err := manifest.Close(); err != nil {
		t.Fatal(err)
	}
	_ = root.Close()
}

func FuzzOpenPointerAndManifestView(f *testing.F) {
	f.Add([]byte("MANIFEST-1\n"), []byte("manifest"))
	f.Add([]byte("MANIFEST-0\n"), []byte("unused"))
	f.Add([]byte("MANIFEST-18446744073709551616\n"), []byte("unused"))
	f.Add([]byte("CURRENT\n"), []byte("unused"))
	f.Fuzz(func(t *testing.T, pointerBytes, manifestBytes []byte) {
		if len(pointerBytes) > 128 || len(manifestBytes) > 4096 {
			return
		}
		pointerBefore := bytes.Clone(pointerBytes)
		manifestBefore := bytes.Clone(manifestBytes)
		trace := &traceLog{}
		current := newFakeFile("CURRENT", pointerBytes, regularMode(), trace)
		selected := newFakeFile("MANIFEST-1", manifestBytes, regularMode(), trace)
		directory := newFakeFS(trace, map[string]fs.File{"CURRENT": current, "MANIFEST-1": selected})
		manifest, err := Open(directory)
		if err != nil {
			if manifest != nil {
				t.Fatalf("failed Open returned manifest: %#v", manifest)
			}
			if current.closeCnt > 1 || selected.closeCnt > 1 {
				t.Fatalf("refusal close counts current=%d selected=%d", current.closeCnt, selected.closeCnt)
			}
			return
		}
		if !bytes.Equal(pointerBytes, pointerBefore) || !bytes.Equal(manifestBytes, manifestBefore) {
			t.Fatal("Open mutated file input")
		}
		if manifest == nil || manifest.Pointer().Name != "MANIFEST-1" || manifest.Pointer().Number != 1 || manifest.Size() != int64(len(manifestBytes)) {
			t.Fatalf("invalid admitted view: %#v", manifest)
		}
		if err := manifest.Close(); err != nil || selected.closeCnt != 1 || current.closeCnt != 1 {
			t.Fatalf("close = %v, counts current=%d selected=%d", err, current.closeCnt, selected.closeCnt)
		}
	})
}

func rawManifestLog() []byte {
	payload := []byte{4, 17}
	typ := byte(1)
	checksum := crc32.Checksum(append([]byte{typ}, payload...), crc32.MakeTable(crc32.Castagnoli))
	masked := (checksum>>15 | checksum<<17) + 0xa282ead8
	frame := make([]byte, 7+len(payload))
	binary.LittleEndian.PutUint32(frame[:4], masked)
	binary.LittleEndian.PutUint16(frame[4:6], uint16(len(payload)))
	frame[6] = typ
	copy(frame[7:], payload)
	return frame
}
