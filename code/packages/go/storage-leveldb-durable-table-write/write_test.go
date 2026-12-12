package storageleveldbdurabletablewrite

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	storageexactwriteat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at"
	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
)

type fakeFile struct {
	events   *[]string
	written  []byte
	writeN   int
	writeErr error
	syncErr  error
	closeErr error
	writes   int
	syncs    int
	closes   int
}

func (file *fakeFile) WriteAt(data []byte, offset int64) (int, error) {
	file.writes++
	*file.events = append(*file.events, "write")
	if offset != 0 {
		return 0, errors.New("unexpected offset")
	}
	n := len(data)
	if file.writeN != -1 {
		n = file.writeN
	}
	if n >= 0 && n <= len(data) {
		file.written = append(file.written, data[:n]...)
	}
	return n, file.writeErr
}

func (file *fakeFile) Sync() error {
	file.syncs++
	*file.events = append(*file.events, "file-sync")
	return file.syncErr
}

func (file *fakeFile) Close() error {
	file.closes++
	*file.events = append(*file.events, "close")
	return file.closeErr
}

type fakeDirectory struct {
	events    []string
	file      File
	createErr error
	dirErr    error
	created   string
	creates   int
	syncs     int
}

type valueDirectory struct{ inner *fakeDirectory }

func (directory valueDirectory) CreateExclusive(name string) (File, error) {
	return directory.inner.CreateExclusive(name)
}

func (directory valueDirectory) Sync() error { return directory.inner.Sync() }

func (directory *fakeDirectory) CreateExclusive(name string) (File, error) {
	directory.creates++
	directory.created = name
	directory.events = append(directory.events, "create")
	return directory.file, directory.createErr
}

func (directory *fakeDirectory) Sync() error {
	directory.syncs++
	directory.events = append(directory.events, "dir-sync")
	return directory.dirErr
}

func cursorAt(number uint64) storageleveldbfilenumberreservation.Cursor {
	cursor, err := storageleveldbfilenumberreservation.NewLive(number, nil)
	if err != nil {
		panic(err)
	}
	return cursor
}

func newDirectory() (*fakeDirectory, *fakeFile) {
	directory := &fakeDirectory{}
	file := &fakeFile{events: &directory.events, writeN: -1}
	directory.file = file
	return directory, file
}

func TestWritePublishesCanonicalTableOnlyAfterFileAndDirectorySync(t *testing.T) {
	directory, file := newDirectory()
	data := []byte("already assembled SST bytes")
	receipt, err := Write(cursorAt(3), data, Limits{MaxTableBytes: 1024}, valueDirectory{inner: directory})
	if err != nil {
		t.Fatal(err)
	}
	if directory.created != "000003.ldb" || !bytes.Equal(file.written, data) || directory.creates != 1 || file.writes != 1 || file.syncs != 1 || file.closes != 1 || directory.syncs != 1 {
		t.Fatalf("directory=%+v file=%+v", directory, file)
	}
	if !reflect.DeepEqual(directory.events, []string{"create", "write", "file-sync", "close", "dir-sync"}) {
		t.Fatalf("effect order=%v", directory.events)
	}
	if receipt.FileNumber != 3 || receipt.FileName != "000003.ldb" || receipt.NextCursor.Next() != 4 || receipt.LastAcknowledged != StageDirectorySynced || receipt.LastAttempted != StageDirectorySyncAttempted || !receipt.Ready || !receipt.EntryMayExist {
		t.Fatalf("success receipt=%+v", receipt)
	}
}

func TestWriteRefusesPreflightInputsWithoutNamespaceCalls(t *testing.T) {
	var typedNil *fakeDirectory
	for name, tc := range map[string]struct {
		directory Directory
		data      []byte
		limits    Limits
		cursor    storageleveldbfilenumberreservation.Cursor
		want      error
	}{
		"nil directory":         {directory: nil, data: []byte("x"), limits: Limits{MaxTableBytes: 10}, cursor: cursorAt(1), want: ErrNilDirectory},
		"typed nil":             {directory: typedNil, data: []byte("x"), limits: Limits{MaxTableBytes: 10}, cursor: cursorAt(1), want: ErrNilDirectory},
		"empty bytes":           {directory: &fakeDirectory{}, data: nil, limits: Limits{MaxTableBytes: 10}, cursor: cursorAt(1), want: ErrEmptyBytes},
		"zero limit":            {directory: &fakeDirectory{}, data: []byte("x"), limits: Limits{}, cursor: cursorAt(1), want: ErrInvalidLimits},
		"unrepresentable limit": {directory: &fakeDirectory{}, data: []byte("x"), limits: Limits{MaxTableBytes: ^uint64(0)}, cursor: cursorAt(1), want: ErrInvalidLimits},
		"over limit":            {directory: &fakeDirectory{}, data: []byte("long"), limits: Limits{MaxTableBytes: 3}, cursor: cursorAt(1), want: ErrTableTooLarge},
		"invalid cursor":        {directory: &fakeDirectory{}, data: []byte("x"), limits: Limits{MaxTableBytes: 3}, cursor: storageleveldbfilenumberreservation.Cursor{}, want: storageleveldbfilenumberreservation.ErrInvalidCursor},
		"exhausted cursor":      {directory: &fakeDirectory{}, data: []byte("x"), limits: Limits{MaxTableBytes: 3}, cursor: cursorAt(^uint64(0)), want: storageleveldbfilenumberreservation.ErrExhausted},
	} {
		t.Run(name, func(t *testing.T) {
			receipt, err := Write(tc.cursor, tc.data, tc.limits, tc.directory)
			if !errors.Is(err, tc.want) || receipt != (Receipt{}) {
				t.Fatalf("Write=(%+v,%v), want zero receipt and %v", receipt, err, tc.want)
			}
			if directory, ok := tc.directory.(*fakeDirectory); ok && directory != nil && directory.creates != 0 {
				t.Fatalf("preflight performed %d create calls", directory.creates)
			}
		})
	}
}

func TestWritePreservesCreateErrorAndClosesAnyTransferredFile(t *testing.T) {
	createErr := errors.New("exclusive create refused")
	closeErr := errors.New("cleanup close refused")
	directory, file := newDirectory()
	directory.createErr = createErr
	file.closeErr = closeErr
	receipt, err := Write(cursorAt(9), []byte("SST"), Limits{MaxTableBytes: 8}, directory)
	if err != createErr || receipt.CleanupCloseError != closeErr {
		t.Fatalf("Write=(%+v,%v), want exact create error and separate close error", receipt, err)
	}
	if !receipt.CreateAttempted || !receipt.EntryMayExist || receipt.NextCursor.Next() != 10 || receipt.LastAcknowledged != StageReserved || receipt.LastAttempted != StageCloseAttempted || receipt.FailureStage != StageCreateAttempted || file.closes != 1 || file.writes != 0 || directory.syncs != 0 {
		t.Fatalf("create failure receipt=%+v file=%+v directory=%+v", receipt, file, directory)
	}
}

func TestWriteHandlesNilCreateResultAndCreateErrorWithTypedNilFile(t *testing.T) {
	var typedNil *fakeFile
	for name, createErr := range map[string]error{"nil-success": nil, "typed-nil-error": errors.New("create raw failure")} {
		t.Run(name, func(t *testing.T) {
			directory := &fakeDirectory{file: typedNil, createErr: createErr}
			receipt, err := Write(cursorAt(2), []byte("SST"), Limits{MaxTableBytes: 8}, directory)
			if !receipt.CreateAttempted || !receipt.EntryMayExist || receipt.NextCursor.Next() != 3 || directory.creates != 1 || directory.syncs != 0 {
				t.Fatalf("receipt=%+v directory=%+v", receipt, directory)
			}
			if createErr == nil && err != ErrNilFile {
				t.Fatalf("typed nil success error=%v, want nil file", err)
			}
			if createErr != nil && err != createErr {
				t.Fatalf("typed nil create error=%v, want exact %v", err, createErr)
			}
		})
	}
}

func TestWritePreservesShortAndDishonestWriteRefusals(t *testing.T) {
	for name, n := range map[string]int{"short": 2, "negative": -2, "over-count": 99} {
		t.Run(name, func(t *testing.T) {
			directory, file := newDirectory()
			file.writeN = n
			receipt, err := Write(cursorAt(4), []byte("whole"), Limits{MaxTableBytes: 10}, directory)
			want := storageexactwriteat.ErrShortWrite
			if name != "short" {
				want = storageexactwriteat.ErrInvalidWriteSize
			}
			if !errors.Is(err, want) || !receipt.EntryMayExist || receipt.LastAcknowledged != StageCreated || receipt.LastAttempted != StageCloseAttempted || receipt.FailureStage != StageWriteAttempted || file.closes != 1 || file.syncs != 0 || directory.syncs != 0 {
				t.Fatalf("Write=(%+v,%v) file=%+v dir=%+v", receipt, err, file, directory)
			}
		})
	}
}

func TestWriteKeepsWriteAndSyncErrorsAheadOfCleanupClose(t *testing.T) {
	writeErr := errors.New("partial writer raw failure")
	closeErr := errors.New("cleanup close error")
	directory, file := newDirectory()
	file.writeN = 2
	file.writeErr = writeErr
	file.closeErr = closeErr
	receipt, err := Write(cursorAt(5), []byte("table"), Limits{MaxTableBytes: 10}, directory)
	if err != writeErr || receipt.CleanupCloseError != closeErr || receipt.LastAttempted != StageCloseAttempted || receipt.FailureStage != StageWriteAttempted || file.closes != 1 || file.syncs != 0 || directory.syncs != 0 {
		t.Fatalf("write failure receipt=%+v err=%v file=%+v", receipt, err, file)
	}

	directory, file = newDirectory()
	syncErr := errors.New("file sync raw failure")
	file.syncErr = syncErr
	file.closeErr = closeErr
	receipt, err = Write(cursorAt(6), []byte("table"), Limits{MaxTableBytes: 10}, directory)
	if err != syncErr || receipt.CleanupCloseError != closeErr || receipt.LastAcknowledged != StageWritten || receipt.LastAttempted != StageCloseAttempted || receipt.FailureStage != StageFileSyncAttempted || file.closes != 1 || directory.syncs != 0 {
		t.Fatalf("sync failure receipt=%+v err=%v file=%+v", receipt, err, file)
	}
}

func TestWriteCloseFailureStopsBeforeDirectorySyncAndIsNotRetried(t *testing.T) {
	directory, file := newDirectory()
	closeErr := errors.New("close raw failure")
	file.closeErr = closeErr
	receipt, err := Write(cursorAt(11), []byte("table"), Limits{MaxTableBytes: 10}, directory)
	if err != closeErr || receipt.LastAcknowledged != StageFileSynced || receipt.LastAttempted != StageCloseAttempted || receipt.FailureStage != StageCloseAttempted || file.closes != 1 || directory.syncs != 0 || !receipt.EntryMayExist || receipt.Ready {
		t.Fatalf("close failure receipt=%+v err=%v file=%+v dir=%+v", receipt, err, file, directory)
	}
}

func TestWritePreservesDirectorySyncErrorAfterClosedFile(t *testing.T) {
	directory, file := newDirectory()
	dirErr := errors.New("directory sync raw failure")
	directory.dirErr = dirErr
	receipt, err := Write(cursorAt(12), []byte("table"), Limits{MaxTableBytes: 10}, directory)
	if err != dirErr || receipt.LastAcknowledged != StageFileClosed || receipt.LastAttempted != StageDirectorySyncAttempted || receipt.FailureStage != StageDirectorySyncAttempted || file.closes != 1 || directory.syncs != 1 || receipt.Ready || receipt.NextCursor.Next() != 13 {
		t.Fatalf("directory sync receipt=%+v err=%v file=%+v dir=%+v", receipt, err, file, directory)
	}
}

func FuzzWriteBoundedReceiptAcrossCallbackCuts(f *testing.F) {
	f.Add([]byte{0, 'a'})
	f.Add([]byte{1, 'b', 'c'})
	f.Add([]byte{2, 1, 2, 3})
	f.Add([]byte{3, 4, 5, 6, 7})
	f.Add([]byte{4, 8, 9})
	f.Add([]byte{5, 10, 11})
	f.Add([]byte{6, 12, 13})
	f.Add([]byte{7, 14, 15})
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 33 {
			raw = raw[:33]
		}
		mode := byte(7)
		data := []byte{0, 1}
		if len(raw) > 0 {
			mode = raw[0] % 8
			if len(raw) > 1 {
				data = bytes.Clone(raw[1:])
				if len(data) < 2 {
					data = append(data, 1)
				}
			}
		}

		directory, file := newDirectory()
		createErr := errors.New("create cut")
		writeErr := errors.New("write cut")
		syncErr := errors.New("file sync cut")
		closeErr := errors.New("close cut")
		dirErr := errors.New("directory sync cut")
		limits := Limits{MaxTableBytes: uint64(len(data))}
		switch mode {
		case 0:
			limits.MaxTableBytes--
		case 1:
			directory.createErr = createErr
		case 2:
			file.writeN = len(data) - 1
		case 3:
			file.writeN = len(data) - 1
			file.writeErr = writeErr
		case 4:
			file.syncErr = syncErr
		case 5:
			file.closeErr = closeErr
		case 6:
			directory.dirErr = dirErr
		}
		if mode == 1 {
			directory.file = file
		}

		receipt, err := Write(cursorAt(3), data, limits, directory)
		if mode == 0 {
			if !errors.Is(err, ErrTableTooLarge) || receipt != (Receipt{}) || directory.creates != 0 {
				t.Fatalf("preflight receipt=%+v err=%v creates=%d", receipt, err, directory.creates)
			}
			return
		}
		if !receipt.CreateAttempted || !receipt.EntryMayExist || receipt.NextCursor.Next() != 4 || receipt.FileName != "000003.ldb" {
			t.Fatalf("post-create-attempt receipt=%+v err=%v", receipt, err)
		}
		wantErr := error(nil)
		wantAck := StageDirectorySynced
		switch mode {
		case 1:
			wantErr, wantAck = createErr, StageReserved
		case 2:
			wantErr, wantAck = storageexactwriteat.ErrShortWrite, StageCreated
		case 3:
			wantErr, wantAck = writeErr, StageCreated
		case 4:
			wantErr, wantAck = syncErr, StageWritten
		case 5:
			wantErr, wantAck = closeErr, StageFileSynced
		case 6:
			wantErr, wantAck = dirErr, StageFileClosed
		}
		if (wantErr == nil && err != nil) || (wantErr != nil && err != wantErr) || receipt.LastAcknowledged != wantAck || receipt.Ready != (mode == 7) {
			t.Fatalf("mode=%d receipt=%+v err=%v want err=%v ack=%d", mode, receipt, err, wantErr, wantAck)
		}
		if directory.creates != 1 || file.closes != 1 || (directory.syncs == 1) != (mode == 6 || mode == 7) {
			t.Fatalf("mode=%d directory=%+v file=%+v", mode, directory, file)
		}
	})
}
