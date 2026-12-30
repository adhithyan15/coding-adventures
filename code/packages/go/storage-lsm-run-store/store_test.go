package storagelsmrunstore

import (
	"bytes"
	"errors"
	"io"
	"io/fs"
	"testing"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	orderedrun "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var (
	errCreate = errors.New("create failed")
	errWrite  = errors.New("write failed")
	errClose  = errors.New("close failed")
	errRemove = errors.New("remove failed")
)

type createScript struct {
	outcome    CreateOutcome
	err        error
	create     bool
	returnFile bool
}

type fakeBackend struct {
	files           map[ID]*fakeFile
	creates         []createScript
	createCalls     int
	removeCalls     int
	removeError     error
	removeThenErr   bool
	openCalls       int
	openErr         error
	openFileOnError bool
	openSizeDelta   int64
	openTypedNil    bool
	failHeader      bool
	readCloseErrors map[ID]error
	readCloseCalls  int
}

type fakeFile struct {
	data         []byte
	writeCalls   int
	failWriteAt  int
	writeErr     error
	shortWriteAt int
	shortCount   int
	closeCalls   int
	closeErr     error
}

type fakeReadFile struct {
	*bytes.Reader
	backend    *fakeBackend
	id         ID
	closeCalls int
}

func newBackend() *fakeBackend { return &fakeBackend{files: make(map[ID]*fakeFile)} }

func (backend *fakeBackend) CreateExclusive(id ID) (io.WriteCloser, CreateOutcome, error) {
	backend.createCalls++
	script := createScript{outcome: CreateCreated, create: true, returnFile: true}
	if len(backend.creates) != 0 {
		script = backend.creates[0]
		backend.creates = backend.creates[1:]
	}
	var file *fakeFile
	if script.create {
		file = &fakeFile{}
		if backend.failHeader {
			file.failWriteAt = 1
			file.writeErr = errWrite
		}
		backend.files[id] = file
	}
	if script.returnFile {
		return file, script.outcome, script.err
	}
	return nil, script.outcome, script.err
}

func (backend *fakeBackend) Open(id ID) (ReadAtCloser, int64, error) {
	backend.openCalls++
	if backend.openTypedNil {
		var file *fakeReadFile
		return file, 0, nil
	}
	file := backend.files[id]
	if file == nil {
		return nil, 0, fs.ErrNotExist
	}
	data := bytes.Clone(file.data)
	reader := &fakeReadFile{Reader: bytes.NewReader(data), backend: backend, id: id}
	if backend.openErr != nil {
		if backend.openFileOnError {
			return reader, int64(len(data)), backend.openErr
		}
		return nil, 0, backend.openErr
	}
	return reader, int64(len(data)) + backend.openSizeDelta, nil
}

func (backend *fakeBackend) Remove(id ID) error {
	backend.removeCalls++
	if backend.removeThenErr && backend.removeCalls == 1 {
		delete(backend.files, id)
		return backend.removeError
	}
	if backend.files[id] == nil {
		return fs.ErrNotExist
	}
	if backend.removeError != nil {
		return backend.removeError
	}
	delete(backend.files, id)
	return nil
}

func (file *fakeFile) Write(data []byte) (int, error) {
	file.writeCalls++
	if file.writeCalls == file.failWriteAt {
		n := 0
		if file.shortCount > 0 {
			n = file.shortCount
			if n > len(data) {
				n = len(data)
			}
			file.data = append(file.data, data[:n]...)
		}
		return n, file.writeErr
	}
	if file.writeCalls == file.shortWriteAt {
		n := file.shortCount
		if n > len(data) {
			n = len(data)
		}
		file.data = append(file.data, data[:n]...)
		return n, nil
	}
	file.data = append(file.data, data...)
	return len(data), nil
}

func (file *fakeFile) Close() error {
	file.closeCalls++
	return file.closeErr
}

func (file *fakeReadFile) Close() error {
	file.closeCalls++
	file.backend.readCloseCalls++
	return file.backend.readCloseErrors[file.id]
}

func testLimits() Limits {
	return Limits{
		Run:         orderedrun.Limits{MaxRunBytes: 2048, MaxEntries: 16, MaxKeyBytes: 128, MaxValueBytes: 256},
		MaxAttempts: 8, MaxRuns: 4, MaxOpenReaders: 2, MaxRetainedBytes: 4096,
	}
}

func encoded(t *testing.T, user string, sequence uint64) []byte {
	t.Helper()
	key, err := internalkey.Encode([]byte(user), sequence, internalkey.KindValue)
	if err != nil {
		t.Fatal(err)
	}
	return key
}

func TestSealedRunRequiresVerifiedMatchingReadBeforeRemove(t *testing.T) {
	backend := newBackend()
	limits := testLimits()
	limits.MaxRetainedBytes = limits.Run.MaxRunBytes
	store, err := New(backend, limits)
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil || writer == nil || attempt.ID != 1 || attempt.Outcome != CreateCreated {
		t.Fatalf("Begin() = (%v, %+v, %v)", writer, attempt, err)
	}
	entries := []memtable.Entry{
		{InternalKey: encoded(t, "a", 4), Value: []byte("new")},
		{InternalKey: encoded(t, "a", 2), Value: []byte("old")},
	}
	for _, entry := range entries {
		if err := writer.Append(entry); err != nil {
			t.Fatal(err)
		}
	}
	receipt, err := writer.Finish()
	if err != nil || !receipt.Sealed || receipt.ID != attempt.ID || receipt.Run.EntryCount != 2 {
		t.Fatalf("Finish() = (%+v, %v)", receipt, err)
	}
	if err := writer.Append(entries[0]); !errors.Is(err, orderedrun.ErrWriterFinished) {
		t.Fatalf("Append after successful Finish() = %v, want ErrWriterFinished", err)
	}
	if got := store.RetainedBytes(); got != receipt.Run.FileBytes {
		t.Fatalf("RetainedBytes() = %d, want exact sealed size %d", got, receipt.Run.FileBytes)
	}
	reader, err := store.Open(attempt.ID)
	if err != nil {
		t.Fatal(err)
	}
	for index, expected := range entries {
		got, more, err := reader.Next()
		if err != nil || !more || !bytes.Equal(got.InternalKey, expected.InternalKey) || !bytes.Equal(got.Value, expected.Value) {
			t.Fatalf("Next[%d] = (%+v, %v, %v)", index, got, more, err)
		}
	}
	if got, more, err := reader.Next(); err != nil || more {
		t.Fatalf("terminal Next() = (%+v, %v, %v)", got, more, err)
	}
	if verified, ok := reader.Verified(); !ok || verified != receipt.Run {
		t.Fatalf("Verified() = (%+v, %v), want %+v", verified, ok, receipt.Run)
	}
	if err := reader.Close(); err != nil {
		t.Fatal(err)
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
	if err := store.Remove(attempt.ID); err != nil {
		t.Fatal(err)
	}
	if backend.removeCalls != 1 || backend.files[attempt.ID] != nil {
		t.Fatalf("Remove effects = calls %d, file=%v", backend.removeCalls, backend.files[attempt.ID])
	}
	if err := store.Remove(attempt.ID); !errors.Is(err, ErrUnknownID) {
		t.Fatalf("second Remove() = %v, want ErrUnknownID", err)
	}
}

func TestUnknownAndNoEffectCreationNeverAuthorizeRemoval(t *testing.T) {
	backend := newBackend()
	backend.creates = []createScript{
		{outcome: CreateNoEffect, err: fs.ErrExist},
		{outcome: CreateUnknown, err: errCreate, create: true, returnFile: true},
	}
	limits := testLimits()
	limits.MaxRetainedBytes = limits.Run.MaxRunBytes
	store, err := New(backend, limits)
	if err != nil {
		t.Fatal(err)
	}
	writer, noEffect, err := store.Begin()
	if writer != nil || !errors.Is(err, fs.ErrExist) || noEffect.ID != 1 || noEffect.Outcome != CreateNoEffect {
		t.Fatalf("no-effect Begin() = (%v, %+v, %v)", writer, noEffect, err)
	}
	if got := store.RetainedBytes(); got != 0 || store.LiveRuns() != 0 {
		t.Fatalf("no-effect accounting retained=%d live=%d", got, store.LiveRuns())
	}
	_, unknown, err := store.Begin()
	if !errors.Is(err, errCreate) || unknown.ID != 2 || unknown.Outcome != CreateUnknown {
		t.Fatalf("unknown Begin() = (%+v, %v)", unknown, err)
	}
	if got := store.RetainedBytes(); got != testLimits().Run.MaxRunBytes || store.LiveRuns() != 1 {
		t.Fatalf("unknown accounting retained=%d live=%d", got, store.LiveRuns())
	}
	if err := store.Remove(unknown.ID); !errors.Is(err, ErrNotOwned) {
		t.Fatalf("Remove(unknown) = %v, want ErrNotOwned", err)
	}
	if backend.removeCalls != 0 {
		t.Fatalf("unknown removal invoked backend %d times", backend.removeCalls)
	}
	if backend.files[unknown.ID].closeCalls != 1 {
		t.Fatalf("unknown returned descriptor close calls=%d", backend.files[unknown.ID].closeCalls)
	}
	if _, attempt, err := store.Begin(); !errors.Is(err, ErrRetainedLimit) || attempt.ID != 0 || backend.createCalls != 2 {
		t.Fatalf("unknown reservation failed to block next create: attempt=%+v err=%v creates=%d", attempt, err, backend.createCalls)
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCreatedHeaderWriteFailureCanBeCleanedUp(t *testing.T) {
	backend := newBackend()
	backend.failHeader = true
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if writer != nil || err != errWrite || attempt.Outcome != CreateCreated || attempt.ID == 0 {
		t.Fatalf("header failure Begin() = writer %v attempt %+v error %v", writer, attempt, err)
	}
	if file := backend.files[attempt.ID]; file.closeCalls != 1 || len(file.data) != 0 {
		t.Fatalf("header failure file close=%d bytes=%d", file.closeCalls, len(file.data))
	}
	if store.RetainedBytes() != testLimits().Run.MaxRunBytes {
		t.Fatal("failed header did not retain conservative reservation")
	}
	if err := store.Remove(attempt.ID); err != nil {
		t.Fatal(err)
	}
}

func TestCreateErrorKeepsKnownOwnershipAndClosesReturnedHandleOnce(t *testing.T) {
	backend := newBackend()
	backend.creates = []createScript{{outcome: CreateCreated, err: errCreate, create: true, returnFile: true}}
	backend.files = make(map[ID]*fakeFile)
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if writer != nil || err != errCreate || attempt.ID != 1 || attempt.Outcome != CreateCreated {
		t.Fatalf("Begin() = (%v, %+v, %v)", writer, attempt, err)
	}
	if file := backend.files[attempt.ID]; file == nil || file.closeCalls != 1 {
		t.Fatalf("returned create handle close state = %+v", file)
	}
	if err := store.Remove(attempt.ID); err != nil {
		t.Fatalf("Remove known-created failed attempt: %v", err)
	}
	if store.RetainedBytes() != 0 || store.LiveRuns() != 0 {
		t.Fatalf("after cleanup retained=%d live=%d", store.RetainedBytes(), store.LiveRuns())
	}
}

func TestPartialWriteAndCloseFailureRemainChargedAndRetryCleanup(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	file := backend.files[attempt.ID]
	file.failWriteAt = 2
	file.writeErr = errWrite
	file.shortCount = 3
	file.closeErr = errClose
	if err := writer.Append(memtable.Entry{InternalKey: encoded(t, "a", 1), Value: []byte("v")}); err != errWrite {
		t.Fatalf("Append error = %v, want exact raw error", err)
	}
	receipt, err := writer.Finish()
	if err != errWrite || receipt.Sealed || receipt.CleanupError != errClose || writer.CleanupError() != errClose {
		t.Fatalf("Finish() = (%+v, %v), cleanup=%v", receipt, err, writer.CleanupError())
	}
	if appendErr := writer.Append(memtable.Entry{}); appendErr != errWrite {
		t.Fatalf("Append after failed Finish() = %v, want sticky original write error", appendErr)
	}
	if file.closeCalls != 1 || store.RetainedBytes() != testLimits().Run.MaxRunBytes {
		t.Fatalf("partial accounting retained=%d close calls=%d", store.RetainedBytes(), file.closeCalls)
	}
	backend.removeThenErr = true
	backend.removeError = errRemove
	if err := store.Remove(attempt.ID); err != errRemove {
		t.Fatalf("first Remove() = %v, want exact error", err)
	}
	if store.RetainedBytes() != testLimits().Run.MaxRunBytes {
		t.Fatal("failed remove released retained budget")
	}
	if err := store.Remove(attempt.ID); err != nil {
		t.Fatalf("retry Remove() = %v, want absent success", err)
	}
	if store.RetainedBytes() != 0 {
		t.Fatalf("cleanup retained %d bytes", store.RetainedBytes())
	}
}

func TestAbortWritesNoFooterKeepsIDUnsealedAndAllowsCleanup(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	file := backend.files[attempt.ID]
	if got := len(file.data); got != 16 {
		t.Fatalf("new run header bytes=%d, want 16", got)
	}
	if err := writer.Abort(); err != nil {
		t.Fatal(err)
	}
	if err := writer.Abort(); err != nil {
		t.Fatalf("repeated Abort()=%v", err)
	}
	if got := len(file.data); got != 16 || file.closeCalls != 1 {
		t.Fatalf("aborted file bytes=%d close calls=%d; want header-only and one close", got, file.closeCalls)
	}
	if _, err := writer.Finish(); !errors.Is(err, ErrWriterClosed) {
		t.Fatalf("Finish after Abort()=%v, want closed", err)
	}
	if err := writer.Append(memtable.Entry{}); !errors.Is(err, ErrWriterClosed) {
		t.Fatalf("Append after Abort()=%v, want closed", err)
	}
	if _, err := store.Open(attempt.ID); !errors.Is(err, ErrRunUnsealed) || backend.openCalls != 0 {
		t.Fatalf("Open aborted ID=%v opens=%d, want admission refusal", err, backend.openCalls)
	}
	if store.RetainedBytes() != testLimits().Run.MaxRunBytes {
		t.Fatal("abort released its conservative reservation")
	}
	if err := store.Remove(attempt.ID); err != nil {
		t.Fatal(err)
	}
	if store.RetainedBytes() != 0 {
		t.Fatal("successful abort cleanup did not release budget")
	}
	_ = store.Close()
}

func TestAbortPreservesAppendAndCloseErrorsAndRetriesCleanup(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	file := backend.files[attempt.ID]
	file.failWriteAt = 2
	file.writeErr = errWrite
	file.shortCount = 2
	file.closeErr = errClose
	if err := writer.Append(memtable.Entry{InternalKey: encoded(t, "a", 1), Value: []byte("value")}); err != errWrite {
		t.Fatalf("Append()=%v, want exact raw write error", err)
	}
	if err := writer.Abort(); err != errWrite {
		t.Fatalf("Abort()=%v, want prior write error", err)
	}
	if writer.CleanupError() != errClose || file.closeCalls != 1 {
		t.Fatalf("cleanup error=%v close calls=%d", writer.CleanupError(), file.closeCalls)
	}
	if got := len(file.data); got != 18 {
		t.Fatalf("partial run bytes=%d, want header plus 2 bytes and no footer", got)
	}
	if err := writer.Abort(); err != errWrite || file.closeCalls != 1 {
		t.Fatalf("repeated Abort()=%v close calls=%d", err, file.closeCalls)
	}
	if _, err := writer.Finish(); err != errWrite || len(file.data) != 18 {
		t.Fatalf("Finish after Abort()=%v bytes=%d", err, len(file.data))
	}
	backend.removeThenErr = true
	backend.removeError = errRemove
	if err := store.Remove(attempt.ID); err != errRemove {
		t.Fatalf("first cleanup=%v, want exact error", err)
	}
	if store.RetainedBytes() != testLimits().Run.MaxRunBytes {
		t.Fatal("failed cleanup released run reservation")
	}
	if err := store.Remove(attempt.ID); err != nil {
		t.Fatalf("cleanup retry=%v, want absent success", err)
	}
	_ = store.Close()
}

func TestStoreClosePreservesExistingWriterPrecedenceAfterAppendFailure(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	file := backend.files[attempt.ID]
	file.failWriteAt = 2
	file.writeErr = errWrite
	file.closeErr = errClose
	entry := memtable.Entry{InternalKey: encoded(t, "a", 1), Value: []byte("v")}
	if err := writer.Append(entry); err != errWrite {
		t.Fatalf("Append()=%v, want exact write error", err)
	}
	if err := store.Close(); err != errClose {
		t.Fatalf("Store.Close()=%v, want exact close error", err)
	}
	if file.closeCalls != 1 || writer.CleanupError() != errClose {
		t.Fatalf("close calls=%d cleanup=%v", file.closeCalls, writer.CleanupError())
	}
	if err := writer.Append(entry); err != ErrStoreClosed {
		t.Fatalf("Append after Store.Close()=%v, want ErrStoreClosed", err)
	}
	if _, err := writer.Finish(); err != ErrWriterClosed {
		t.Fatalf("Finish after Store.Close()=%v, want ErrWriterClosed", err)
	}
	if err := writer.Abort(); err != errWrite {
		t.Fatalf("Abort after Store.Close()=%v, want prior Append error", err)
	}
	if writer.CleanupError() != errClose || file.closeCalls != 1 {
		t.Fatalf("post-close cleanup=%v calls=%d", writer.CleanupError(), file.closeCalls)
	}
}

func TestAbortAfterFinishDoesNotRevokeSealedRun(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	entry := memtable.Entry{InternalKey: encoded(t, "a", 1), Value: []byte("value")}
	if err := writer.Append(entry); err != nil {
		t.Fatal(err)
	}
	receipt, err := writer.Finish()
	if err != nil || !receipt.Sealed {
		t.Fatalf("Finish()=(%+v,%v)", receipt, err)
	}
	if err := writer.Abort(); err != nil {
		t.Fatalf("Abort sealed writer=%v", err)
	}
	if store.state.records[attempt.ID].state != runSealed || store.state.records[attempt.ID].receipt != receipt.Run {
		t.Fatal("Abort revoked or changed the sealed run")
	}
	reader, err := store.Open(attempt.ID)
	if err != nil {
		t.Fatal(err)
	}
	if got, more, err := reader.Next(); err != nil || !more || !bytes.Equal(got.InternalKey, entry.InternalKey) {
		t.Fatalf("sealed Next()=(%+v,%v,%v)", got, more, err)
	}
	if _, more, err := reader.Next(); err != nil || more {
		t.Fatalf("sealed EOF=(%v,%v)", more, err)
	}
	_ = store.Close()
}

func TestCapacityPreflightAndFailedOpenAreNoEffect(t *testing.T) {
	backend := newBackend()
	limits := testLimits()
	limits.MaxAttempts = 1
	limits.MaxRuns = 1
	limits.MaxRetainedBytes = limits.Run.MaxRunBytes
	store, err := New(backend, limits)
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if _, _, err := store.Begin(); !errors.Is(err, ErrWriterActive) || backend.createCalls != 1 {
		t.Fatalf("active-writer preflight = %v creates=%d", err, backend.createCalls)
	}
	if _, err := store.Open(attempt.ID); !errors.Is(err, ErrRunUnsealed) || backend.openCalls != 0 {
		t.Fatalf("unsealed Open() = %v opens=%d", err, backend.openCalls)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	backend.openSizeDelta = 1
	if _, err := store.Open(attempt.ID); !errors.Is(err, ErrExtentMismatch) {
		t.Fatalf("changed extent Open() = %v", err)
	}
	if backend.readCloseCalls != 1 {
		t.Fatalf("failed Open closed %d times", backend.readCloseCalls)
	}
	if _, _, err := store.Begin(); !errors.Is(err, ErrAttemptLimit) || backend.createCalls != 1 {
		t.Fatalf("attempt limit = %v creates=%d", err, backend.createCalls)
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestReaderRejectsChangedBytesAndClosesAfterFailure(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if err := writer.Append(memtable.Entry{InternalKey: encoded(t, "a", 1), Value: []byte("value")}); err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	backend.files[attempt.ID].data[20] ^= 0x01
	reader, err := store.Open(attempt.ID)
	if err != nil {
		t.Fatal(err)
	}
	_, _, err = reader.Next()
	if err == nil {
		t.Fatal("Next accepted a changed record")
	}
	if _, ok := reader.Verified(); ok {
		t.Fatal("corrupt reader reported verified receipt")
	}
	closes := backend.readCloseCalls
	if closes != 1 {
		t.Fatalf("corrupt reader close count=%d", closes)
	}
	if _, _, again := reader.Next(); again != err {
		t.Fatalf("sticky read error %v, want %v", again, err)
	}
	if backend.readCloseCalls != closes {
		t.Fatal("terminal reader retried close")
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestReaderRequiresReceiptMatchAtVerifiedEOF(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if err := writer.Append(memtable.Entry{InternalKey: encoded(t, "a", 1), Value: []byte("value")}); err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	store.state.records[attempt.ID].receipt.Checksum++
	reader, err := store.Open(attempt.ID)
	if err != nil {
		t.Fatal(err)
	}
	if _, more, err := reader.Next(); err != nil || !more {
		t.Fatalf("entry Next() = more %v, error %v", more, err)
	}
	if _, more, err := reader.Next(); !errors.Is(err, ErrReceiptMismatch) || more {
		t.Fatalf("EOF Next() = more %v, error %v; want ErrReceiptMismatch", more, err)
	}
	if _, ok := reader.Verified(); ok {
		t.Fatal("receipt mismatch reported verified")
	}
	if backend.readCloseCalls != 1 {
		t.Fatalf("reader close count=%d", backend.readCloseCalls)
	}
	_ = store.Close()
}

func TestCloseClosesActiveHandlesButLeavesExplicitCleanupAvailable(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, first, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	reader, err := store.Open(first.ID)
	if err != nil {
		t.Fatal(err)
	}
	second, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
	if backend.readCloseCalls != 1 || backend.files[attempt.ID].closeCalls != 1 {
		t.Fatalf("Close resource counts read=%d writer=%d", backend.readCloseCalls, backend.files[attempt.ID].closeCalls)
	}
	if got := len(backend.files[attempt.ID].data); got != 16 {
		t.Fatalf("Store.Close wrote an active-run footer: bytes=%d", got)
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
	if _, _, err := reader.Next(); !errors.Is(err, ErrReaderClosed) {
		t.Fatalf("reader after Store.Close = %v", err)
	}
	if _, err := store.Open(first.ID); !errors.Is(err, ErrStoreClosed) {
		t.Fatalf("Open after Store.Close = %v", err)
	}
	if err := store.Remove(first.ID); err != nil {
		t.Fatalf("Remove after Store.Close = %v", err)
	}
	if err := store.Remove(second.ID()); err != nil {
		t.Fatalf("Remove active-created file after Store.Close = %v", err)
	}
}

func TestNewRejectsBadLimitsBeforeBackendCalls(t *testing.T) {
	backend := newBackend()
	limits := testLimits()
	limits.Run.MaxRunBytes = 39
	if _, err := New(backend, limits); !errors.Is(err, ErrInvalidLimits) {
		t.Fatalf("New() = %v, want ErrInvalidLimits", err)
	}
	if backend.createCalls != 0 || backend.openCalls != 0 || backend.removeCalls != 0 {
		t.Fatal("limit validation called backend")
	}
}

func TestTypedNilBackendHandlesAreRejectedWithoutMethodCalls(t *testing.T) {
	var nilBackend *fakeBackend
	if _, err := New(nilBackend, testLimits()); !errors.Is(err, ErrNilBackend) {
		t.Fatalf("New(typed nil) = %v", err)
	}
	backend := newBackend()
	backend.creates = []createScript{{outcome: CreateCreated, create: false, returnFile: true}}
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if writer != nil || !errors.Is(err, ErrNilFile) || attempt.ID != 1 {
		t.Fatalf("typed-nil create = writer %v attempt %+v error %v", writer, attempt, err)
	}
	if err := store.Remove(attempt.ID); err != nil {
		t.Fatal(err)
	}
	backend2 := newBackend()
	store2, err := New(backend2, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err = store2.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	backend2.openTypedNil = true
	if _, err := store2.Open(attempt.ID); !errors.Is(err, ErrNilFile) {
		t.Fatalf("typed-nil open = %v", err)
	}
	if backend2.readCloseCalls != 0 {
		t.Fatalf("typed-nil open invoked Close %d times", backend2.readCloseCalls)
	}
	_ = store2.Close()
}

func TestReaderLimitAndCloseErrorAreReportedExactlyOnce(t *testing.T) {
	backend := newBackend()
	limits := testLimits()
	limits.MaxOpenReaders = 1
	store, err := New(backend, limits)
	if err != nil {
		t.Fatal(err)
	}
	writer, first, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	writer, second, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	reader, err := store.Open(first.ID)
	if err != nil {
		t.Fatal(err)
	}
	opens := backend.openCalls
	if _, err := store.Open(first.ID); !errors.Is(err, ErrRunOpen) || backend.openCalls != opens {
		t.Fatalf("duplicate reader error=%v opens=%d want %d", err, backend.openCalls, opens)
	}
	if _, err := store.Open(second.ID); !errors.Is(err, ErrReaderLimit) || backend.openCalls != opens {
		t.Fatalf("reader limit error=%v opens=%d want %d", err, backend.openCalls, opens)
	}
	backend.readCloseErrors = map[ID]error{first.ID: errClose}
	if err := store.Close(); err != errClose {
		t.Fatalf("Store.Close() = %v, want exact reader close error", err)
	}
	if err := store.Close(); err != errClose {
		t.Fatalf("repeated Store.Close() = %v, want same error", err)
	}
	if backend.readCloseCalls != 1 || backend.files[second.ID].closeCalls != 1 {
		t.Fatalf("close counts reader=%d writer=%d", backend.readCloseCalls, backend.files[second.ID].closeCalls)
	}
	if err := reader.Close(); err != errClose {
		t.Fatalf("repeated reader Close() = %v, want original close error", err)
	}
}

func TestOpenPreservesRawErrorAndClosesReturnedHandle(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	backend.openErr = errCreate
	backend.openFileOnError = true
	backend.readCloseErrors = map[ID]error{attempt.ID: errClose}
	if _, err := store.Open(attempt.ID); err != errCreate {
		t.Fatalf("Open() error=%v, want exact raw error", err)
	}
	if backend.readCloseCalls != 1 || store.state.readers[attempt.ID] != nil {
		t.Fatalf("partial Open handle close calls=%d reader slot=%v", backend.readCloseCalls, store.state.readers[attempt.ID])
	}
	_ = store.Close()
}

func TestOpenWithReceiptRetainsEveryFailedAdmissionClose(t *testing.T) {
	tests := []struct {
		name             string
		configure        func(*fakeBackend, ID)
		wantPrimary      error
		wantAcquired     bool
		wantCloseAttempt bool
		wantCloseError   error
	}{
		{
			name: "backend error after returning handle",
			configure: func(backend *fakeBackend, _ ID) {
				backend.openErr = errCreate
				backend.openFileOnError = true
			},
			wantPrimary: errCreate, wantAcquired: true, wantCloseAttempt: true, wantCloseError: errClose,
		},
		{
			name: "backend error after handle close succeeds",
			configure: func(backend *fakeBackend, _ ID) {
				backend.openErr = errCreate
				backend.openFileOnError = true
				backend.readCloseErrors = map[ID]error{}
			},
			wantPrimary: errCreate, wantAcquired: true, wantCloseAttempt: true,
		},
		{
			name: "extent mismatch",
			configure: func(backend *fakeBackend, _ ID) {
				backend.openSizeDelta = 1
			},
			wantPrimary: ErrExtentMismatch, wantAcquired: true, wantCloseAttempt: true, wantCloseError: errClose,
		},
		{
			name: "ordered run admission error",
			configure: func(backend *fakeBackend, id ID) {
				backend.files[id].data[0] ^= 0x40
			},
			wantPrimary: orderedrun.ErrInvalidHeader, wantAcquired: true, wantCloseAttempt: true, wantCloseError: errClose,
		},
		{
			name: "typed nil is no acquired handle",
			configure: func(backend *fakeBackend, _ ID) {
				backend.openTypedNil = true
			},
			wantPrimary: ErrNilFile,
		},
		{
			name: "backend error without handle",
			configure: func(backend *fakeBackend, _ ID) {
				backend.openErr = errCreate
			},
			wantPrimary: errCreate,
		},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			backend := newBackend()
			limits := testLimits()
			limits.MaxOpenReaders = 1
			store, err := New(backend, limits)
			if err != nil {
				t.Fatal(err)
			}
			writer, attempt, err := store.Begin()
			if err != nil {
				t.Fatal(err)
			}
			if _, err := writer.Finish(); err != nil {
				t.Fatal(err)
			}
			test.configure(backend, attempt.ID)
			if test.name != "backend error after handle close succeeds" {
				backend.readCloseErrors = map[ID]error{attempt.ID: errClose}
			}

			reader, receipt, openErr := store.OpenWithReceipt(attempt.ID)
			if reader != nil || openErr != test.wantPrimary {
				t.Fatalf("OpenWithReceipt()=(%v,%+v,%v), want primary %v", reader, receipt, openErr, test.wantPrimary)
			}
			if receipt.ID != attempt.ID || receipt.HandleAcquired != test.wantAcquired || receipt.CloseAttempted != test.wantCloseAttempt || receipt.CloseError != test.wantCloseError {
				t.Fatalf("receipt=%+v, want acquired handle and exact close refusal", receipt)
			}
			wantCloseCalls := 0
			if test.wantCloseAttempt {
				wantCloseCalls = 1
			}
			if backend.readCloseCalls != wantCloseCalls || store.state.readers[attempt.ID] != nil || store.LiveRuns() != 1 {
				t.Fatalf("close calls=%d reader slot=%v live runs=%d", backend.readCloseCalls, store.state.readers[attempt.ID], store.LiveRuns())
			}

			// A refusal did not register a reader. After clearing the injected
			// backend failures, the same sealed ID can use the sole reader slot.
			backend.openErr = nil
			backend.openFileOnError = false
			backend.openTypedNil = false
			backend.openSizeDelta = 0
			backend.readCloseErrors = nil
			if test.name == "ordered run admission error" {
				backend.files[attempt.ID].data[0] ^= 0x40
			}
			reopened, successReceipt, reopenErr := store.OpenWithReceipt(attempt.ID)
			if reopenErr != nil || reopened == nil || !successReceipt.HandleAcquired || successReceipt.CloseAttempted || successReceipt.CloseError != nil {
				t.Fatalf("successful reopen=(%v,%+v,%v)", reopened, successReceipt, reopenErr)
			}
			if err := reopened.Close(); err != nil {
				t.Fatalf("close reopened reader: %v", err)
			}
			_ = store.Close()
		})
	}
}

func TestOpenWithReceiptReportsValidationRefusalWithoutHandle(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	reader, receipt, openErr := store.OpenWithReceipt(9)
	if reader != nil || openErr != ErrUnknownID || receipt != (OpenReceipt{ID: 9}) || backend.openCalls != 0 {
		t.Fatalf("unknown admission=(%v,%+v,%v) opens=%d", reader, receipt, openErr, backend.openCalls)
	}
	_ = store.Close()
}

func TestOpenStructuralRefusalClosesHandle(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	backend.files[attempt.ID].data[0] ^= 1
	if _, err := store.Open(attempt.ID); !errors.Is(err, orderedrun.ErrInvalidHeader) {
		t.Fatalf("Open() bad header = %v", err)
	}
	if backend.readCloseCalls != 1 {
		t.Fatalf("structural refusal close calls=%d", backend.readCloseCalls)
	}
	_ = store.Close()
}

func TestReaderCloseErrorPreventsVerifiedReceipt(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	if err := writer.Append(memtable.Entry{InternalKey: encoded(t, "a", 1), Value: []byte("v")}); err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatal(err)
	}
	backend.readCloseErrors = map[ID]error{attempt.ID: errClose}
	reader, err := store.Open(attempt.ID)
	if err != nil {
		t.Fatal(err)
	}
	if _, more, err := reader.Next(); err != nil || !more {
		t.Fatalf("entry Next() = more %v, error %v", more, err)
	}
	if _, more, err := reader.Next(); err != errClose || more {
		t.Fatalf("EOF close error = more %v, error %v", more, err)
	}
	if _, ok := reader.Verified(); ok {
		t.Fatal("reader with failed close reported verified")
	}
	if backend.readCloseCalls != 1 {
		t.Fatalf("lower Close calls=%d", backend.readCloseCalls)
	}
	if err := store.Close(); err != nil {
		t.Fatalf("Store.Close() after reader already surfaced close refusal = %v", err)
	}
}

func TestStoreCloseUsesAscendingReaderIDForFirstError(t *testing.T) {
	backend := newBackend()
	limits := testLimits()
	limits.MaxOpenReaders = 3
	store, err := New(backend, limits)
	if err != nil {
		t.Fatal(err)
	}
	var ids []ID
	for index := 0; index < 2; index++ {
		writer, attempt, err := store.Begin()
		if err != nil {
			t.Fatal(err)
		}
		if _, err := writer.Finish(); err != nil {
			t.Fatal(err)
		}
		ids = append(ids, attempt.ID)
	}
	readerErrors := map[ID]error{ids[0]: errWrite, ids[1]: errClose}
	backend.readCloseErrors = readerErrors
	for _, id := range ids {
		if _, err := store.Open(id); err != nil {
			t.Fatal(err)
		}
	}
	if err := store.Close(); err != errWrite {
		t.Fatalf("Store.Close() = %v, want first ascending-ID close error", err)
	}
	if backend.readCloseCalls != 2 {
		t.Fatalf("reader close calls=%d", backend.readCloseCalls)
	}
	if err := store.Close(); err != errWrite {
		t.Fatalf("repeated Store.Close() = %v", err)
	}
}

func FuzzRunStoreBoundedAttempts(f *testing.F) {
	f.Add([]byte{0, 1, 2, 0, 1})
	f.Add([]byte{2, 2, 2})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 48 {
			data = data[:48]
		}
		backend := newBackend()
		for _, value := range data {
			switch value % 3 {
			case 0:
				backend.creates = append(backend.creates, createScript{outcome: CreateCreated, create: true, returnFile: true})
			case 1:
				backend.creates = append(backend.creates, createScript{outcome: CreateNoEffect, err: fs.ErrExist})
			default:
				backend.creates = append(backend.creates, createScript{outcome: CreateUnknown, err: errCreate})
			}
		}
		limits := testLimits()
		limits.MaxAttempts = 8
		limits.MaxRuns = 4
		limits.MaxRetainedBytes = 3 * limits.Run.MaxRunBytes
		store, err := New(backend, limits)
		if err != nil {
			t.Fatal(err)
		}
		var previous ID
		for index := 0; index < 8; index++ {
			writer, attempt, beginErr := store.Begin()
			if errors.Is(beginErr, ErrAttemptLimit) || errors.Is(beginErr, ErrRunLimit) || errors.Is(beginErr, ErrRetainedLimit) {
				break
			}
			if attempt.ID == 0 || attempt.ID <= previous {
				t.Fatalf("nonmonotonic attempt ID %d after %d", attempt.ID, previous)
			}
			previous = attempt.ID
			if writer != nil {
				if _, finishErr := writer.Finish(); finishErr != nil {
					t.Fatal(finishErr)
				}
				if removeErr := store.Remove(attempt.ID); removeErr != nil {
					t.Fatal(removeErr)
				}
			} else if attempt.Outcome == CreateUnknown {
				if removeErr := store.Remove(attempt.ID); !errors.Is(removeErr, ErrNotOwned) {
					t.Fatalf("unknown remove = %v", removeErr)
				}
			}
			if store.Attempts() > limits.MaxAttempts || store.LiveRuns() > limits.MaxRuns || store.RetainedBytes() > limits.MaxRetainedBytes {
				t.Fatalf("bounds exceeded attempts=%d runs=%d bytes=%d", store.Attempts(), store.LiveRuns(), store.RetainedBytes())
			}
			if beginErr != nil && attempt.Outcome == CreateNoEffect {
				continue
			}
		}
		if err := store.Close(); err != nil {
			t.Fatal(err)
		}
	})
}

func TestZeroValuesReturnTypedRefusals(t *testing.T) {
	var store *Store
	if _, _, err := store.Begin(); !errors.Is(err, ErrNilBackend) {
		t.Fatalf("nil Store.Begin() = %v", err)
	}
	if reader, receipt, err := store.OpenWithReceipt(1); reader != nil || receipt != (OpenReceipt{ID: 1}) || !errors.Is(err, ErrNilBackend) {
		t.Fatalf("nil Store.OpenWithReceipt()=(%v,%+v,%v)", reader, receipt, err)
	}
	if _, err := store.Open(1); !errors.Is(err, ErrNilBackend) {
		t.Fatalf("nil Store.Open() = %v", err)
	}
	if err := store.Remove(1); !errors.Is(err, ErrNilBackend) {
		t.Fatalf("nil Store.Remove() = %v", err)
	}
	if store.Close() != nil || store.Attempts() != 0 || store.LiveRuns() != 0 || store.RetainedBytes() != 0 {
		t.Fatal("nil Store accessors/Close returned unexpected state")
	}
	var writer *Writer
	if writer.ID() != 0 || writer.Append(memtable.Entry{}) == nil || writer.CleanupError() != nil {
		t.Fatal("nil Writer accessors/refusal mismatch")
	}
	if _, err := writer.Finish(); !errors.Is(err, ErrWriterClosed) {
		t.Fatalf("nil Writer.Finish() = %v", err)
	}
	var reader *RunReader
	if _, _, err := reader.Next(); !errors.Is(err, ErrReaderClosed) {
		t.Fatalf("nil Reader.Next() = %v", err)
	}
	if _, ok := reader.Verified(); ok || reader.CleanupError() != nil || reader.Close() != nil {
		t.Fatal("nil Reader accessors/Close returned unexpected state")
	}
}

func TestZeroStoreCopyAndCloseKeepLegacyIndependentZeroBehavior(t *testing.T) {
	var store Store
	copyBeforeClose := store
	if _, _, err := store.Begin(); !errors.Is(err, ErrAttemptLimit) {
		t.Fatalf("zero Store.Begin() = %v, want ErrAttemptLimit", err)
	}
	if reader, receipt, err := store.OpenWithReceipt(1); reader != nil || receipt != (OpenReceipt{ID: 1}) || !errors.Is(err, ErrUnknownID) {
		t.Fatalf("zero Store.OpenWithReceipt()=(%v,%+v,%v), want unknown ID", reader, receipt, err)
	}
	if err := store.Remove(1); !errors.Is(err, ErrUnknownID) {
		t.Fatalf("zero Store.Remove() = %v, want ErrUnknownID", err)
	}
	if err := store.Close(); err != nil {
		t.Fatalf("zero Store.Close() = %v", err)
	}
	if _, _, err := store.Begin(); !errors.Is(err, ErrStoreClosed) {
		t.Fatalf("closed zero Store.Begin() = %v, want ErrStoreClosed", err)
	}
	if _, err := store.Open(1); !errors.Is(err, ErrStoreClosed) {
		t.Fatalf("closed zero Store.Open() = %v, want ErrStoreClosed", err)
	}
	if err := store.Remove(1); !errors.Is(err, ErrUnknownID) {
		t.Fatalf("closed zero Store.Remove() = %v, want ErrUnknownID", err)
	}
	// A value copied before either zero wrapper has state remains independent.
	if _, _, err := copyBeforeClose.Begin(); !errors.Is(err, ErrAttemptLimit) {
		t.Fatalf("independent zero copy Begin() = %v, want ErrAttemptLimit", err)
	}
	if err := copyBeforeClose.Close(); err != nil {
		t.Fatalf("independent zero copy Close() = %v", err)
	}
	if _, _, err := store.Begin(); !errors.Is(err, ErrStoreClosed) {
		t.Fatalf("closing zero copy affected original: Begin() = %v", err)
	}
}

func TestCopiedStoreSharesWriterCloseAndHandleOwnerSurvivesWrapperReassignment(t *testing.T) {
	oldBackend := newBackend()
	store, err := New(oldBackend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	alias := *store
	writer, attempt, err := alias.Begin()
	if err != nil || attempt.ID != 1 {
		t.Fatalf("Begin()=(%v,%+v,%v)", writer, attempt, err)
	}
	newBackend := newBackend()
	replacement, err := New(newBackend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	*store = *replacement
	entry := memtable.Entry{InternalKey: encoded(t, "a", 1), Value: []byte("v")}
	if err := writer.Append(entry); err != nil {
		t.Fatalf("writer redirected by wrapper assignment: %v", err)
	}
	receipt, err := writer.Finish()
	if err != nil || !receipt.Sealed || receipt.ID != attempt.ID {
		t.Fatalf("old writer Finish()=(%+v,%v)", receipt, err)
	}
	if newBackend.files[attempt.ID] != nil || oldBackend.files[attempt.ID] == nil {
		t.Fatal("writer used reassigned Store backend")
	}
	reader, err := alias.Open(attempt.ID)
	if err != nil {
		t.Fatalf("issuer alias Open() = %v", err)
	}
	if got, more, err := reader.Next(); err != nil || !more || !bytes.Equal(got.Value, entry.Value) {
		t.Fatalf("old reader first Next()=(%+v,%v,%v)", got, more, err)
	}
	if _, more, err := reader.Next(); err != nil || more {
		t.Fatalf("old reader EOF Next()=(more=%v, err=%v)", more, err)
	}
	if err := alias.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Finish(); err != nil {
		t.Fatalf("finished writer receipt lost after alias Close: %v", err)
	}
	if err := alias.Remove(attempt.ID); err != nil {
		t.Fatalf("old alias lost issuer state after wrapper assignment: %v", err)
	}
	if oldBackend.files[attempt.ID] != nil {
		t.Fatal("issuer backend file not removed")
	}
}

func TestCopiedStoreCloseIsSharedExactlyOnce(t *testing.T) {
	backend := newBackend()
	store, err := New(backend, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	alias := *store
	writer, _, err := store.Begin()
	if err != nil {
		t.Fatal(err)
	}
	file := backend.files[writer.ID()]
	file.closeErr = errClose
	if err := alias.Close(); err != errClose {
		t.Fatalf("alias Close() = %v, want %v", err, errClose)
	}
	if err := store.Close(); err != errClose {
		t.Fatalf("shared repeated Close() = %v, want retained %v", err, errClose)
	}
	if file.closeCalls != 1 {
		t.Fatalf("active writer close calls=%d, want exactly one", file.closeCalls)
	}
	if _, _, err := store.Begin(); !errors.Is(err, ErrStoreClosed) {
		t.Fatalf("original Begin after alias Close() = %v", err)
	}
}

func TestCopiedStoreSharesReaderLimitAndCloseOnce(t *testing.T) {
	backend := newBackend()
	limits := testLimits()
	limits.MaxOpenReaders = 1
	store, err := New(backend, limits)
	if err != nil {
		t.Fatal(err)
	}
	var ids []ID
	for range 2 {
		writer, attempt, err := store.Begin()
		if err != nil {
			t.Fatal(err)
		}
		if _, err := writer.Finish(); err != nil {
			t.Fatal(err)
		}
		ids = append(ids, attempt.ID)
	}
	firstAlias := *store
	backend.readCloseErrors = map[ID]error{ids[0]: errClose}
	reader, err := firstAlias.Open(ids[0])
	if err != nil || reader == nil {
		t.Fatalf("first alias Open()=(%v,%v)", reader, err)
	}
	afterOpen := *store
	if other, err := afterOpen.Open(ids[1]); other != nil || !errors.Is(err, ErrReaderLimit) {
		t.Fatalf("copy Open past shared reader limit()=(%v,%v), want ErrReaderLimit", other, err)
	}
	if backend.openCalls != 1 {
		t.Fatalf("reader-limit refusal called Backend.Open; calls=%d", backend.openCalls)
	}
	if err := afterOpen.Close(); err != errClose {
		t.Fatalf("alias Close()=%v, want reader close error %v", err, errClose)
	}
	if backend.readCloseCalls != 1 {
		t.Fatalf("shared Close reader close calls=%d, want exactly one", backend.readCloseCalls)
	}
	if err := store.Close(); err != errClose {
		t.Fatalf("repeated Close()=%v, want retained error %v", err, errClose)
	}
	if _, err := firstAlias.Open(ids[1]); !errors.Is(err, ErrStoreClosed) {
		t.Fatalf("original alias Open after Close() = %v, want ErrStoreClosed", err)
	}
	if err := store.Remove(ids[0]); err != nil {
		t.Fatalf("shared owner lost known ID after Close: %v", err)
	}
}

// FuzzOpenWithReceiptAdmissionModel crosses handle acquisition with the
// backend-open, extent, codec, and successful admission paths. Its second
// input toggles close refusal, so both exact successful close and unresolved
// close outcomes remain observable.
func FuzzOpenWithReceiptAdmissionModel(f *testing.F) {
	for mode := byte(0); mode < 6; mode++ {
		f.Add(mode, byte(0))
		f.Add(mode, byte(1))
	}
	f.Fuzz(func(t *testing.T, mode, flags byte) {
		backend := newBackend()
		limits := testLimits()
		limits.MaxOpenReaders = 1
		store, err := New(backend, limits)
		if err != nil {
			t.Fatal(err)
		}
		writer, attempt, err := store.Begin()
		if err != nil {
			t.Fatal(err)
		}
		if _, err := writer.Finish(); err != nil {
			t.Fatal(err)
		}

		mode %= 6
		closeRefuses := flags&1 != 0
		var wantPrimary error
		wantAcquired, wantCloseAttempted := true, false
		switch mode {
		case 0:
			backend.openErr = errCreate
			backend.openFileOnError = true
			wantPrimary, wantCloseAttempted = errCreate, true
		case 1:
			backend.openSizeDelta = 1
			wantPrimary, wantCloseAttempted = ErrExtentMismatch, true
		case 2:
			backend.files[attempt.ID].data[0] ^= 0x40
			wantPrimary, wantCloseAttempted = orderedrun.ErrInvalidHeader, true
		case 3:
			// A valid Open transfers the handle to RunReader.
		case 4:
			backend.openTypedNil = true
			wantPrimary, wantAcquired = ErrNilFile, false
		case 5:
			backend.openErr = errCreate
			wantPrimary, wantAcquired = errCreate, false
		}
		if closeRefuses && wantCloseAttempted {
			backend.readCloseErrors = map[ID]error{attempt.ID: errClose}
		}

		reader, receipt, openErr := store.OpenWithReceipt(attempt.ID)
		if openErr != wantPrimary {
			t.Fatalf("primary error=%v want exact %v", openErr, wantPrimary)
		}
		wantCloseError := error(nil)
		if closeRefuses && wantCloseAttempted {
			wantCloseError = errClose
		}
		if receipt != (OpenReceipt{ID: attempt.ID, HandleAcquired: wantAcquired, CloseAttempted: wantCloseAttempted, CloseError: wantCloseError}) {
			t.Fatalf("receipt=%+v acquired=%v closeAttempted=%v closeError=%v", receipt, wantAcquired, wantCloseAttempted, wantCloseError)
		}
		if mode == 3 {
			if reader == nil || store.state.readers[attempt.ID] != reader || backend.readCloseCalls != 0 {
				t.Fatalf("successful admission reader=%v slot=%v closes=%d", reader, store.state.readers[attempt.ID], backend.readCloseCalls)
			}
			if err := reader.Close(); err != nil {
				t.Fatal(err)
			}
		} else {
			if reader != nil || store.state.readers[attempt.ID] != nil {
				t.Fatalf("failed admission reader=%v slot=%v", reader, store.state.readers[attempt.ID])
			}
			wantCalls := 0
			if wantCloseAttempted {
				wantCalls = 1
			}
			if backend.readCloseCalls != wantCalls {
				t.Fatalf("close calls=%d want %d", backend.readCloseCalls, wantCalls)
			}
		}
		_ = store.Close()
	})
}
