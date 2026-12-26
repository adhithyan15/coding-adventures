package storagelsmrunbatch

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"reflect"
	"sort"
	"testing"

	storagecrc32c "github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c"
	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	orderedrun "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run"
	runstore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-store"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var (
	errWrite       = errors.New("batch fake write failure")
	errClose       = errors.New("batch fake close failure")
	errRemove      = errors.New("batch fake remove failure")
	errOpen        = errors.New("batch fake open failure")
	errCreate      = errors.New("batch fake create failure")
	errReaderClose = errors.New("batch fake reader close failure")
)

type createScript struct {
	outcome runstore.CreateOutcome
	err     error
	create  bool
}

type memoryBackend struct {
	files            map[runstore.ID]*memoryFile
	createScripts    map[runstore.ID]createScript
	removeErrors     map[runstore.ID][]error
	openErrors       map[runstore.ID]error
	openHandleErrors map[runstore.ID]error
	closeErrors      map[runstore.ID]error
	removeCalls      []runstore.ID
	openCalls        []runstore.ID
	readerCloses     []runstore.ID
	events           []string
	outputWriteID    runstore.ID
	outputWriteCall  int
	outputWriteError error
}

type memoryFile struct {
	id          runstore.ID
	backend     *memoryBackend
	data        []byte
	writeCalls  int
	failWriteAt int
	writeErr    error
	closeCalls  int
	closeErr    error
}

type memoryReader struct {
	data       []byte
	closeErr   error
	closeCalls int
	backend    *memoryBackend
	id         runstore.ID
}

func newMemoryBackend() *memoryBackend {
	return &memoryBackend{
		files: make(map[runstore.ID]*memoryFile), createScripts: make(map[runstore.ID]createScript),
		removeErrors: make(map[runstore.ID][]error), openErrors: make(map[runstore.ID]error), closeErrors: make(map[runstore.ID]error),
		openHandleErrors: make(map[runstore.ID]error),
	}
}

func (backend *memoryBackend) CreateExclusive(id runstore.ID) (io.WriteCloser, runstore.CreateOutcome, error) {
	backend.events = append(backend.events, fmt.Sprintf("create:%d", id))
	script, scripted := backend.createScripts[id]
	if !scripted {
		script = createScript{outcome: runstore.CreateCreated, create: true}
	}
	if !script.create {
		return nil, script.outcome, script.err
	}
	file := &memoryFile{id: id, backend: backend, closeErr: backend.closeErrors[id]}
	if id == backend.outputWriteID {
		file.failWriteAt = backend.outputWriteCall
		file.writeErr = backend.outputWriteError
	}
	backend.files[id] = file
	return file, script.outcome, script.err
}

func (backend *memoryBackend) Open(id runstore.ID) (runstore.ReadAtCloser, int64, error) {
	backend.events = append(backend.events, fmt.Sprintf("open:%d", id))
	backend.openCalls = append(backend.openCalls, id)
	file := backend.files[id]
	if err := backend.openHandleErrors[id]; err != nil {
		if file == nil {
			return nil, 0, fs.ErrNotExist
		}
		return &memoryReader{data: bytes.Clone(file.data), closeErr: backend.closeErrors[id], backend: backend, id: id}, int64(len(file.data)), err
	}
	if err := backend.openErrors[id]; err != nil {
		return nil, 0, err
	}
	if file == nil {
		return nil, 0, fs.ErrNotExist
	}
	return &memoryReader{data: bytes.Clone(file.data), closeErr: backend.closeErrors[id], backend: backend, id: id}, int64(len(file.data)), nil
}

func (backend *memoryBackend) Remove(id runstore.ID) error {
	backend.events = append(backend.events, fmt.Sprintf("remove:%d", id))
	backend.removeCalls = append(backend.removeCalls, id)
	if queued := backend.removeErrors[id]; len(queued) != 0 {
		err := queued[0]
		backend.removeErrors[id] = queued[1:]
		return err
	}
	if backend.files[id] == nil {
		return fs.ErrNotExist
	}
	delete(backend.files, id)
	return nil
}

func (file *memoryFile) Write(p []byte) (int, error) {
	file.writeCalls++
	if file.writeCalls == file.failWriteAt {
		return 0, file.writeErr
	}
	file.data = append(file.data, p...)
	return len(p), nil
}

func (file *memoryFile) Close() error {
	file.closeCalls++
	file.backend.events = append(file.backend.events, fmt.Sprintf("close-writer:%d", file.id))
	return file.closeErr
}

func (reader *memoryReader) ReadAt(p []byte, off int64) (int, error) {
	if off < 0 || off >= int64(len(reader.data)) {
		return 0, io.EOF
	}
	n := copy(p, reader.data[off:])
	if n != len(p) {
		return n, io.EOF
	}
	return n, nil
}

func (reader *memoryReader) Close() error {
	reader.closeCalls++
	reader.backend.readerCloses = append(reader.backend.readerCloses, reader.id)
	reader.backend.events = append(reader.backend.events, fmt.Sprintf("close-reader:%d", reader.id))
	return reader.closeErr
}

func makeStore(t *testing.T, backend *memoryBackend) *runstore.Store {
	t.Helper()
	store, err := runstore.New(backend, runstore.Limits{
		Run:         orderedrun.Limits{MaxRunBytes: 1 << 16, MaxEntries: 256, MaxKeyBytes: 512, MaxValueBytes: 1 << 14},
		MaxAttempts: 128, MaxRuns: 64, MaxOpenReaders: 32, MaxRetainedBytes: 1 << 22,
	})
	if err != nil {
		t.Fatal(err)
	}
	return store
}

func internalEntry(t *testing.T, user string, sequence uint64, kind internalkey.Kind, value string) memtable.Entry {
	t.Helper()
	key, err := internalkey.Encode([]byte(user), sequence, kind)
	if err != nil {
		t.Fatal(err)
	}
	return memtable.Entry{InternalKey: key, Value: []byte(value)}
}

func makeRun(t *testing.T, store *runstore.Store, entries []memtable.Entry) runstore.ID {
	t.Helper()
	ordered := cloneEntries(entries)
	sort.SliceStable(ordered, func(i, j int) bool {
		comparison, err := internalkey.Compare(ordered[i].InternalKey, ordered[j].InternalKey)
		if err != nil {
			t.Fatalf("compare: %v", err)
		}
		return comparison < 0
	})
	writer, attempt, err := store.Begin()
	if err != nil {
		t.Fatalf("Begin input: %v", err)
	}
	for _, entry := range ordered {
		if err := writer.Append(entry); err != nil {
			t.Fatalf("Append input: %v", err)
		}
	}
	receipt, err := writer.Finish()
	if err != nil || !receipt.Sealed {
		t.Fatalf("Finish input: receipt=%+v err=%v", receipt, err)
	}
	return attempt.ID
}

func readRun(t *testing.T, store *runstore.Store, id runstore.ID) []memtable.Entry {
	t.Helper()
	reader, err := store.Open(id)
	if err != nil {
		t.Fatalf("Open(%d): %v", id, err)
	}
	var entries []memtable.Entry
	for {
		entry, more, err := reader.Next()
		if err != nil {
			t.Fatalf("Next(%d): %v", id, err)
		}
		if !more {
			break
		}
		entries = append(entries, entry)
	}
	if _, ok := reader.Verified(); !ok {
		t.Fatalf("run %d did not verify", id)
	}
	return entries
}

func cloneEntries(entries []memtable.Entry) []memtable.Entry {
	cloned := make([]memtable.Entry, len(entries))
	for index, entry := range entries {
		cloned[index] = memtable.Entry{InternalKey: bytes.Clone(entry.InternalKey), Value: bytes.Clone(entry.Value)}
	}
	return cloned
}

func sameEntries(left, right []memtable.Entry) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if !bytes.Equal(left[index].InternalKey, right[index].InternalKey) || !bytes.Equal(left[index].Value, right[index].Value) {
			return false
		}
	}
	return true
}

func TestExecuteStableOrderedBatchPreservesTombstonesAndEarliestTie(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	one := makeRun(t, store, []memtable.Entry{
		internalEntry(t, "a", 8, internalkey.KindValue, "first-a8"),
		internalEntry(t, "c", 5, internalkey.KindDeletion, ""),
	})
	two := makeRun(t, store, []memtable.Entry{
		internalEntry(t, "a", 8, internalkey.KindValue, "later-a8"),
		internalEntry(t, "a", 6, internalkey.KindDeletion, ""),
		internalEntry(t, "b", 3, internalkey.KindValue, "b3"),
	})
	three := makeRun(t, store, []memtable.Entry{
		internalEntry(t, "d", 1, internalkey.KindValue, "d1"),
	})
	inputIDs := []runstore.ID{one, two, three}
	receipt, err := Execute(store, inputIDs, Limits{MaxFanIn: 3, MaxRetainedHeadBytes: 4096})
	if err != nil || receipt.Phase != PhaseOutputSealed || receipt.OutputRun.ID == 0 {
		t.Fatalf("Execute()=(%+v,%v)", receipt, err)
	}
	if receipt.EntryCount != 5 || receipt.OutputRun.Run.EntryCount != 5 {
		t.Fatalf("entry count=%d run receipt=%+v", receipt.EntryCount, receipt.OutputRun.Run)
	}
	if len(receipt.InputIDs) != len(inputIDs) {
		t.Fatalf("receipt input IDs=%v, want %v", receipt.InputIDs, inputIDs)
	}
	for index, id := range inputIDs {
		if receipt.InputIDs[index] != id {
			t.Fatalf("receipt input IDs=%v, want %v", receipt.InputIDs, inputIDs)
		}
	}
	want := []memtable.Entry{
		internalEntry(t, "a", 8, internalkey.KindValue, "first-a8"),
		internalEntry(t, "a", 6, internalkey.KindDeletion, ""),
		internalEntry(t, "b", 3, internalkey.KindValue, "b3"),
		internalEntry(t, "c", 5, internalkey.KindDeletion, ""),
		internalEntry(t, "d", 1, internalkey.KindValue, "d1"),
	}
	if got := readRun(t, store, receipt.OutputAttempt.ID); !sameEntries(got, want) {
		t.Fatalf("merged entries=%+v, want %+v", got, want)
	}
	if !sameEntries(readRun(t, store, one), sortedCopy(t, []memtable.Entry{
		internalEntry(t, "a", 8, internalkey.KindValue, "first-a8"),
		internalEntry(t, "c", 5, internalkey.KindDeletion, ""),
	})) {
		t.Fatal("first input changed")
	}
	if !sameEntries(readRun(t, store, two), sortedCopy(t, []memtable.Entry{
		internalEntry(t, "a", 8, internalkey.KindValue, "later-a8"),
		internalEntry(t, "a", 6, internalkey.KindDeletion, ""),
		internalEntry(t, "b", 3, internalkey.KindValue, "b3"),
	})) {
		t.Fatal("second input changed")
	}
	_ = store.Close()
}

func TestExecuteSingletonEmptyRunProducesSealedEmptyRun(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	input := makeRun(t, store, nil)
	receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 0})
	if err != nil || receipt.Phase != PhaseOutputSealed || receipt.EntryCount != 0 || receipt.OutputRun.Run.EntryCount != 0 {
		t.Fatalf("empty Execute()=(%+v,%v)", receipt, err)
	}
	if got := readRun(t, store, receipt.OutputAttempt.ID); len(got) != 0 {
		t.Fatalf("empty output has %d entries", len(got))
	}
	_ = store.Close()
}

func TestExecuteLateFrameFailureAbortsAndRetainsExactCleanupID(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	input := makeRun(t, store, []memtable.Entry{
		internalEntry(t, "a", 3, internalkey.KindValue, "a"),
		internalEntry(t, "b", 2, internalkey.KindValue, "b"),
		internalEntry(t, "c", 1, internalkey.KindValue, "c"),
	})
	file := backend.files[input]
	third := int64(16)
	for frame := 0; frame < 2; frame++ {
		keyBytes := int64(binary.LittleEndian.Uint32(file.data[third : third+4]))
		valueBytes := int64(binary.LittleEndian.Uint64(file.data[third+4 : third+12]))
		third += 12 + keyBytes + valueBytes + 4
	}
	thirdKey := int64(binary.LittleEndian.Uint32(file.data[third : third+4]))
	thirdValue := int64(binary.LittleEndian.Uint64(file.data[third+4 : third+12]))
	checksum := third + 12 + thirdKey + thirdValue
	file.data[checksum] ^= 0x40
	outputID := runstore.ID(store.Attempts() + 1)
	backend.removeErrors[outputID] = []error{errRemove}
	receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 4096})
	if !errors.Is(err, orderedrun.ErrRecordChecksum) {
		t.Fatalf("Execute() error=%v, want record checksum", err)
	}
	if receipt.OutputAttempt.ID != outputID || receipt.Phase != PhaseOutputAttempted || receipt.EntryCount != 1 {
		t.Fatalf("partial receipt=%+v", receipt)
	}
	if backend.files[input] == nil {
		t.Fatal("failed output cleanup removed an input run")
	}
	if len(receipt.Cleanup) != 1 || receipt.Cleanup[0].ID != outputID || receipt.Cleanup[0].Kind != CleanupRemoveOutput || receipt.Cleanup[0].Err != errRemove {
		t.Fatalf("cleanup=%+v, want exact output ID %d", receipt.Cleanup, outputID)
	}
	if _, openErr := store.Open(outputID); openErr != runstore.ErrRunUnsealed {
		t.Fatalf("partial output Open()=%v, want unsealed refusal", openErr)
	}
	if err := store.Remove(outputID); err != nil {
		t.Fatalf("retry Remove(%d): %v", outputID, err)
	}
	if _, openErr := store.Open(outputID); openErr != runstore.ErrUnknownID {
		t.Fatalf("removed output Open()=%v", openErr)
	}
	_ = store.Close()
}

func TestExecuteLateReaderCloseFailureDoesNotSealOutput(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	input := makeRun(t, store, []memtable.Entry{
		internalEntry(t, "a", 2, internalkey.KindValue, "a"),
		internalEntry(t, "b", 1, internalkey.KindValue, "b"),
	})
	backend.closeErrors[input] = errClose
	outputID := runstore.ID(store.Attempts() + 1)
	receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 1024})
	if err != errClose || receipt.OutputAttempt.ID != outputID || receipt.Phase != PhaseOutputAttempted {
		t.Fatalf("Execute()=(%+v,%v), want late close error", receipt, err)
	}
	if _, openErr := store.Open(outputID); openErr != runstore.ErrUnknownID {
		t.Fatalf("failed output Open()=%v, want removed output", openErr)
	}
	_ = store.Close()
}

func TestExecuteLateFooterFailureAfterOutputPrefixDoesNotSeal(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	input := makeRun(t, store, []memtable.Entry{
		internalEntry(t, "a", 3, internalkey.KindValue, "a"),
		internalEntry(t, "b", 2, internalkey.KindValue, "b"),
		internalEntry(t, "c", 1, internalkey.KindValue, "c"),
	})
	file := backend.files[input]
	footer := file.data[len(file.data)-24:]
	footer[16] ^= 1
	binary.LittleEndian.PutUint32(footer[20:24], storagecrc32c.Checksum(footer[:20]))
	outputID := runstore.ID(store.Attempts() + 1)
	backend.removeErrors[outputID] = []error{errRemove}
	receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 4096})
	if err != orderedrun.ErrAggregateChecksum {
		t.Fatalf("Execute() error=%v, want exact aggregate error", err)
	}
	if receipt.EntryCount != 1 || receipt.OutputAttempt.ID != outputID || receipt.Phase != PhaseOutputAttempted {
		t.Fatalf("partial footer receipt=%+v", receipt)
	}
	if _, openErr := store.Open(outputID); openErr != runstore.ErrRunUnsealed {
		t.Fatalf("prefix output Open()=%v, want unsealed refusal", openErr)
	}
	if err := store.Remove(outputID); err != nil {
		t.Fatalf("retry Remove(%d): %v", outputID, err)
	}
	_ = store.Close()
}

func TestExecuteOutputWriteAndFinishFailuresKeepFirstError(t *testing.T) {
	t.Run("append", func(t *testing.T) {
		backend := newMemoryBackend()
		store := makeStore(t, backend)
		input := makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "value")})
		outputID := runstore.ID(store.Attempts() + 1)
		backend.createScripts[outputID] = createScript{outcome: runstore.CreateCreated, create: true}
		backendWriteFailure := errWrite
		backend.closeErrors[outputID] = errClose
		// The backend installs the file at Begin; script the output after the
		// input has already been created.
		backend.createScripts[outputID] = createScript{outcome: runstore.CreateCreated, create: true}
		backend.outputWriteID = outputID
		backend.outputWriteCall = 2
		backend.outputWriteError = backendWriteFailure
		receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 1024})
		if err != errWrite || receipt.OutputAttempt.ID != outputID {
			t.Fatalf("Execute()=(%+v,%v)", receipt, err)
		}
		if len(receipt.Cleanup) != 1 || receipt.Cleanup[0].Err != errClose {
			t.Fatalf("cleanup=%+v", receipt.Cleanup)
		}
		_ = store.Close()
	})
	t.Run("finish", func(t *testing.T) {
		backend := newMemoryBackend()
		store := makeStore(t, backend)
		input := makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "value")})
		outputID := runstore.ID(store.Attempts() + 1)
		backend.outputWriteID = outputID
		backend.outputWriteCall = 3
		backend.outputWriteError = errWrite
		backend.removeErrors[outputID] = []error{errRemove}
		receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 1024})
		if err != errWrite || receipt.OutputAttempt.ID != outputID || receipt.OutputRun.Sealed {
			t.Fatalf("Execute()=(%+v,%v)", receipt, err)
		}
		if len(receipt.Cleanup) != 1 || receipt.Cleanup[0].Err != errRemove {
			t.Fatalf("cleanup=%+v", receipt.Cleanup)
		}
		if _, openErr := store.Open(outputID); openErr != runstore.ErrRunUnsealed {
			t.Fatalf("unsealed finish output Open()=%v", openErr)
		}
		if err := store.Remove(outputID); err != nil {
			t.Fatalf("retry removal: %v", err)
		}
		_ = store.Close()
	})
}

func TestExecuteBeginOutcomeControlsOutputCleanup(t *testing.T) {
	for _, test := range []struct {
		name    string
		outcome runstore.CreateOutcome
		create  bool
		wantErr error
		removes int
	}{
		{name: "created", outcome: runstore.CreateCreated, create: true, wantErr: errWrite, removes: 1},
		{name: "no-effect", outcome: runstore.CreateNoEffect, wantErr: fs.ErrExist, removes: 0},
		{name: "unknown", outcome: runstore.CreateUnknown, create: true, wantErr: runstore.ErrBackendContract, removes: 0},
	} {
		t.Run(test.name, func(t *testing.T) {
			backend := newMemoryBackend()
			store := makeStore(t, backend)
			input := makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "v")})
			outputID := runstore.ID(store.Attempts() + 1)
			backend.createScripts[outputID] = createScript{outcome: test.outcome, err: test.wantErr, create: test.create}
			if test.outcome == runstore.CreateUnknown {
				backend.createScripts[outputID] = createScript{outcome: test.outcome, create: true}
			}
			receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 1024})
			if err != test.wantErr || receipt.OutputAttempt.ID != outputID || receipt.OutputAttempt.Outcome != test.outcome {
				t.Fatalf("Execute()=(%+v,%v), want exact %v", receipt, err, test.wantErr)
			}
			if len(backend.removeCalls) != test.removes {
				t.Fatalf("remove calls=%v, want %d", backend.removeCalls, test.removes)
			}
			if test.removes == 0 && len(receipt.Cleanup) != 0 {
				t.Fatalf("non-created outcome reported cleanup: %+v", receipt.Cleanup)
			}
			if test.outcome == runstore.CreateUnknown {
				if err := store.Remove(outputID); err != runstore.ErrNotOwned {
					t.Fatalf("Unknown ID removal=%v, want ErrNotOwned", err)
				}
			}
			_ = store.Close()
		})
	}
}

func TestExecuteInvalidInputsRefuseBeforeBackendEffects(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	if receipt, err := Execute(nil, []runstore.ID{1}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 1}); err != ErrNilStore || receipt.Phase != PhaseNoOutputAttempt {
		t.Fatalf("Execute(nil)=(%+v,%v), want ErrNilStore", receipt, err)
	}
	for _, test := range []struct {
		ids    []runstore.ID
		limits Limits
		want   error
	}{
		{ids: nil, limits: Limits{MaxFanIn: 2}, want: ErrEmptyBatch},
		{ids: []runstore.ID{1}, limits: Limits{}, want: ErrInvalidLimits},
		{ids: []runstore.ID{1, 2}, limits: Limits{MaxFanIn: 1}, want: ErrBatchTooWide},
		{ids: []runstore.ID{1, 0}, limits: Limits{MaxFanIn: 2}, want: ErrInvalidID},
		{ids: []runstore.ID{1, 1}, limits: Limits{MaxFanIn: 2}, want: ErrInvalidID},
	} {
		if receipt, err := Execute(store, test.ids, test.limits); err != test.want || receipt.Phase != PhaseNoOutputAttempt {
			t.Fatalf("Execute(%v)=(%+v,%v), want %v", test.ids, receipt, err, test.want)
		}
	}
	if len(backend.openCalls) != 0 || store.Attempts() != 0 || len(backend.removeCalls) != 0 {
		t.Fatalf("preflight had effects: opens=%v attempts=%d removes=%v", backend.openCalls, store.Attempts(), backend.removeCalls)
	}
	_ = store.Close()
}

func TestExecuteOpenFailureClosesAcquiredReadersInInputOrderBeforeOutput(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	one := makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "a")})
	two := makeRun(t, store, []memtable.Entry{internalEntry(t, "b", 1, internalkey.KindValue, "b")})
	backend.openErrors[two] = errOpen
	receipt, err := Execute(store, []runstore.ID{one, two}, Limits{MaxFanIn: 2, MaxRetainedHeadBytes: 1024})
	if err != errOpen || receipt.Phase != PhaseNoOutputAttempt {
		t.Fatalf("Execute()=(%+v,%v), want open error before output", receipt, err)
	}
	if !equalIDs(backend.openCalls, []runstore.ID{one, two}) || !equalIDs(backend.readerCloses, []runstore.ID{one}) {
		t.Fatalf("open order=%v close order=%v", backend.openCalls, backend.readerCloses)
	}
	if store.Attempts() != 2 {
		t.Fatalf("output was attempted: attempts=%d", store.Attempts())
	}
	_ = store.Close()
}

func TestExecuteRetainsFailedAdmissionCloseBeforeEarlierReaderSweep(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	one := makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "a")})
	two := makeRun(t, store, []memtable.Entry{internalEntry(t, "b", 1, internalkey.KindValue, "b")})
	backend.openHandleErrors[two] = errOpen
	backend.closeErrors[two] = errReaderClose
	backend.closeErrors[one] = errClose
	backend.events = nil

	receipt, err := Execute(store, []runstore.ID{one, two}, Limits{MaxFanIn: 2, MaxRetainedHeadBytes: 1024})
	if err != errOpen || receipt.Phase != PhaseNoOutputAttempt {
		t.Fatalf("Execute()=(%+v,%v), want primary backend-open error before output", receipt, err)
	}
	wantCleanup := []CleanupFailure{
		{Kind: CleanupReaderClose, ID: two, Err: errReaderClose},
		{Kind: CleanupReaderClose, ID: one, Err: errClose},
	}
	if !reflect.DeepEqual(receipt.Cleanup, wantCleanup) {
		t.Fatalf("cleanup=%+v, want failed admission before earlier reader sweep %+v", receipt.Cleanup, wantCleanup)
	}
	wantEvents := []string{
		fmt.Sprintf("open:%d", one), fmt.Sprintf("open:%d", two),
		fmt.Sprintf("close-reader:%d", two), fmt.Sprintf("close-reader:%d", one),
	}
	if !reflect.DeepEqual(backend.events, wantEvents) {
		t.Fatalf("callbacks=%v, want %v", backend.events, wantEvents)
	}
	if store.Attempts() != 2 || len(backend.removeCalls) != 0 {
		t.Fatalf("failed admission changed ownership or attempted output: attempts=%d removes=%v", store.Attempts(), backend.removeCalls)
	}
	_ = store.Close()
}

func TestExecutePrimeFailureClosesOpenedReaderBeforeOutputAttempt(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	input := makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "value")})
	file := backend.files[input]
	keyBytes := int64(binary.LittleEndian.Uint32(file.data[16:20]))
	valueBytes := int64(binary.LittleEndian.Uint64(file.data[20:28]))
	checksumOffset := 16 + 12 + keyBytes + valueBytes
	file.data[checksumOffset] ^= 0x40
	backend.closeErrors[input] = errReaderClose
	backend.events = nil
	beforeAttempts := store.Attempts()

	receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 1024})
	if err != orderedrun.ErrRecordChecksum || receipt.Phase != PhaseNoOutputAttempt {
		t.Fatalf("prime failure=(%+v,%v), want record checksum before output", receipt, err)
	}
	if store.Attempts() != beforeAttempts {
		t.Fatalf("priming failure issued output ID: attempts %d -> %d", beforeAttempts, store.Attempts())
	}
	if len(receipt.Cleanup) != 1 || receipt.Cleanup[0].Kind != CleanupReaderClose || receipt.Cleanup[0].ID != input || receipt.Cleanup[0].Err != errReaderClose {
		t.Fatalf("priming cleanup=%+v, want exact reader close failure", receipt.Cleanup)
	}
	wantEvents := []string{fmt.Sprintf("open:%d", input), fmt.Sprintf("close-reader:%d", input)}
	if !reflect.DeepEqual(backend.events, wantEvents) {
		t.Fatalf("priming callbacks=%v, want %v", backend.events, wantEvents)
	}
	_ = store.Close()
}

func TestExecuteBeginCreateErrorPreservesCloseAndRemoveDiagnostics(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	input := makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "value")})
	outputID := runstore.ID(store.Attempts() + 1)
	backend.createScripts[outputID] = createScript{outcome: runstore.CreateCreated, err: errCreate, create: true}
	backend.closeErrors[outputID] = errClose
	backend.closeErrors[input] = errReaderClose
	backend.removeErrors[outputID] = []error{errRemove}
	backend.events = nil

	receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 1024})
	if err != errCreate || receipt.Phase != PhaseOutputAttempted || receipt.OutputAttempt.ID != outputID {
		t.Fatalf("Begin create refusal=(%+v,%v), want exact create error and issued ID", receipt, err)
	}
	wantCleanup := []CleanupFailure{
		{Kind: CleanupWriterClose, ID: outputID, Err: errClose},
		{Kind: CleanupReaderClose, ID: input, Err: errReaderClose},
		{Kind: CleanupRemoveOutput, ID: outputID, Err: errRemove},
	}
	if !reflect.DeepEqual(receipt.Cleanup, wantCleanup) {
		t.Fatalf("Begin cleanup order=%+v, want %+v", receipt.Cleanup, wantCleanup)
	}
	wantEvents := []string{
		fmt.Sprintf("open:%d", input), fmt.Sprintf("create:%d", outputID),
		fmt.Sprintf("close-writer:%d", outputID), fmt.Sprintf("close-reader:%d", input), fmt.Sprintf("remove:%d", outputID),
	}
	if !reflect.DeepEqual(backend.events, wantEvents) {
		t.Fatalf("Begin callbacks=%v, want %v", backend.events, wantEvents)
	}
	_ = store.Close()
}

func TestExecuteFinishCloseErrorKeepsRawErrorAndCleanupOrder(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	input := makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "value")})
	outputID := runstore.ID(store.Attempts() + 1)
	backend.closeErrors[outputID] = errClose
	backend.removeErrors[outputID] = []error{errRemove}
	backend.events = nil

	receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 1024})
	if err != errClose || receipt.Phase != PhaseOutputAttempted || receipt.OutputAttempt.ID != outputID || receipt.OutputRun.Sealed || receipt.OutputRun.CleanupError != errClose {
		t.Fatalf("Finish close refusal=(%+v,%v), want exact close failure", receipt, err)
	}
	wantCleanup := []CleanupFailure{
		{Kind: CleanupWriterClose, ID: outputID, Err: errClose},
		{Kind: CleanupRemoveOutput, ID: outputID, Err: errRemove},
	}
	if !reflect.DeepEqual(receipt.Cleanup, wantCleanup) {
		t.Fatalf("Finish cleanup order=%+v, want %+v", receipt.Cleanup, wantCleanup)
	}
	wantEvents := []string{
		fmt.Sprintf("open:%d", input), fmt.Sprintf("create:%d", outputID),
		fmt.Sprintf("close-reader:%d", input), fmt.Sprintf("close-writer:%d", outputID), fmt.Sprintf("remove:%d", outputID),
	}
	if !reflect.DeepEqual(backend.events, wantEvents) {
		t.Fatalf("Finish callbacks=%v, want %v", backend.events, wantEvents)
	}
	_ = store.Close()
}

func TestExecuteBeginRefusalDistinguishesUnissuedOutputID(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	input := makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "a")})
	if _, _, err := store.Begin(); err != nil {
		t.Fatalf("make existing writer active: %v", err)
	}
	before := store.Attempts()
	receipt, err := Execute(store, []runstore.ID{input}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 1024})
	if err != runstore.ErrWriterActive || receipt.Phase != PhaseBeginRefused || receipt.OutputAttempt.ID != 0 {
		t.Fatalf("Execute()=(%+v,%v), want no-ID Begin refusal", receipt, err)
	}
	if store.Attempts() != before || len(backend.removeCalls) != 0 {
		t.Fatalf("Begin refusal changed attempts/removals: %d/%v", store.Attempts(), backend.removeCalls)
	}
	if err := store.Close(); err != nil {
		t.Fatal(err)
	}
}

func sortedCopy(t *testing.T, entries []memtable.Entry) []memtable.Entry {
	t.Helper()
	copy := cloneEntries(entries)
	sort.SliceStable(copy, func(i, j int) bool {
		comparison, err := internalkey.Compare(copy[i].InternalKey, copy[j].InternalKey)
		if err != nil {
			t.Fatal(err)
		}
		return comparison < 0
	})
	return copy
}

func equalIDs(left, right []runstore.ID) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}

func FuzzBatchReceiptAndBoundedOutput(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3}, uint8(4), uint8(1))
	f.Add([]byte{}, uint8(0), uint8(0))
	f.Fuzz(func(t *testing.T, input []byte, failWriteCall, failFinish uint8) {
		if len(input) > 20 {
			input = input[:20]
		}
		backend := newMemoryBackend()
		store := makeStore(t, backend)
		entries := make([]memtable.Entry, 0, len(input))
		for index, value := range input {
			entries = append(entries, internalEntry(t, string([]byte{'a' + byte(index%8)}), uint64(len(input)-index), internalkey.KindValue, string([]byte{value})))
		}
		id := makeRun(t, store, entries)
		outputID := runstore.ID(store.Attempts() + 1)
		call := int(failWriteCall % 5)
		if failFinish%2 == 1 {
			call = 3
		}
		if call != 0 {
			backend.outputWriteID = outputID
			backend.outputWriteCall = call
			backend.outputWriteError = errWrite
		}
		receipt, err := Execute(store, []runstore.ID{id}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 4096})
		if err == nil {
			if receipt.Phase != PhaseOutputSealed || receipt.OutputRun.Run.EntryCount != receipt.EntryCount {
				t.Fatalf("successful receipt invariant: %+v", receipt)
			}
		} else if receipt.Phase == PhaseOutputSealed || receipt.OutputRun.Sealed {
			t.Fatalf("failed operation reported sealed output: %+v, %v", receipt, err)
		}
		if store.RetainedBytes() > 1<<22 || store.Attempts() > 128 {
			t.Fatalf("store bounds exceeded: bytes=%d attempts=%d", store.RetainedBytes(), store.Attempts())
		}
		_ = store.Close()
	})
}
