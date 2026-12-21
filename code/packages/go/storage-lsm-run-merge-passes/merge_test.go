package storagelsmrunmergepasses

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"reflect"
	"sort"
	"testing"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	orderedrun "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-ordered-run"
	batch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-batch"
	schedule "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-batch-schedule"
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
		removeErrors: make(map[runstore.ID][]error), openErrors: make(map[runstore.ID]error), openHandleErrors: make(map[runstore.ID]error), closeErrors: make(map[runstore.ID]error),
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

func mergeLimits(fanIn uint64) Limits {
	return Limits{FanIn: fanIn, MaxRetainedHeadBytes: 1 << 16, MaxBatches: 64, MaxEntries: 1 << 20,
		MaxOutputBytes: 1 << 24, MaxTemporaryRuns: 64, MaxLiveTemporaryRuns: 64, MaxLiveTemporaryBytes: 1 << 22}
}

func TestExecuteAllPassesPreserveTiesTombstonesAndOriginals(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	entries := [][]memtable.Entry{
		{internalEntry(t, "a", 9, internalkey.KindValue, "first"), internalEntry(t, "b", 8, internalkey.KindDeletion, "")},
		{internalEntry(t, "a", 9, internalkey.KindValue, "later"), internalEntry(t, "c", 4, internalkey.KindValue, "c4")},
		{},
		{internalEntry(t, "a", 7, internalkey.KindValue, "a7")},
		{internalEntry(t, "d", 2, internalkey.KindDeletion, "")},
	}
	ids := make([]runstore.ID, len(entries))
	for i := range entries {
		ids[i] = makeRun(t, store, entries[i])
	}
	result, err := Execute(store, ids, mergeLimits(2))
	if err != nil {
		t.Fatal(err)
	}
	if result.BatchCount != 6 || !result.FinalVerified {
		t.Fatalf("receipt=%+v", result)
	}
	all := append([]memtable.Entry{}, entries[0]...)
	for _, group := range entries[1:] {
		all = append(all, group...)
	}
	sort.SliceStable(all, func(i, j int) bool {
		c, e := internalkey.Compare(all[i].InternalKey, all[j].InternalKey)
		if e != nil {
			t.Fatal(e)
		}
		return c < 0
	})
	want := make([]memtable.Entry, 0, len(all))
	for _, entry := range all {
		if len(want) == 0 || !bytes.Equal(want[len(want)-1].InternalKey, entry.InternalKey) {
			want = append(want, entry)
		}
	}
	if got := readRun(t, store, result.FinalID); !sameEntries(got, want) {
		t.Fatalf("got=%v want=%v", got, want)
	}
	if !reflect.DeepEqual(result.OriginalIDs, ids) {
		t.Fatalf("original IDs changed: %v", result.OriginalIDs)
	}
	for _, id := range ids {
		if backend.files[id] == nil {
			t.Fatalf("original %d removed", id)
		}
	}
}

func TestExecuteEmptyAndSingletonDoNotCreateOutputs(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	if got, err := Execute(store, nil, mergeLimits(2)); err != nil || got.FinalID != 0 {
		t.Fatalf("empty=%+v err=%v", got, err)
	}
	id := makeRun(t, store, nil)
	events := len(backend.events)
	got, err := Execute(store, []runstore.ID{id}, mergeLimits(2))
	if err != nil || got.FinalID != id || got.FinalVerified || len(backend.events) != events {
		t.Fatalf("single=%+v err=%v", got, err)
	}
}

func TestExecutePreflightsPlanAndRejectsFutureID(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil), makeRun(t, store, nil)}
	attempts, events := store.Attempts(), len(backend.events)
	limits := mergeLimits(2)
	limits.MaxBatches = 2
	if _, err := Execute(store, ids, limits); !errors.Is(err, ErrBatchBudget) || store.Attempts() != attempts || len(backend.events) != events {
		t.Fatalf("plan preflight err=%v", err)
	}
	if _, err := Execute(store, []runstore.ID{ids[0], ids[1], 4, ids[2]}, mergeLimits(2)); !errors.Is(err, ErrInvalidID) || store.Attempts() != attempts || len(backend.events) != events {
		t.Fatalf("future ID admitted: err=%v", err)
	}
}

func TestExecuteAggregateRefusalCleansOnlyOutput(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "a")}), makeRun(t, store, []memtable.Entry{internalEntry(t, "b", 1, internalkey.KindValue, "b")})}
	limits := mergeLimits(2)
	limits.MaxEntries = 1
	result, err := Execute(store, ids, limits)
	if !errors.Is(err, ErrEntryBudget) || len(result.Batches) != 1 {
		t.Fatalf("result=%+v err=%v", result, err)
	}
	output := result.Batches[0].Receipt.OutputRun.ID
	if output == 0 || backend.files[output] != nil {
		t.Fatalf("output %d remained", output)
	}
	for _, id := range ids {
		if backend.files[id] == nil {
			t.Fatalf("original %d removed", id)
		}
	}
}

func TestExecuteIntermediateCleanupFailureIsRetained(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil), makeRun(t, store, nil)}
	backend.removeErrors[4] = []error{errRemove}
	result, err := Execute(store, ids, mergeLimits(2))
	if err != nil || !reflect.DeepEqual(result.RetryIDs, []runstore.ID{4}) || len(result.Cleanup) != 1 || result.Cleanup[0].Kind != batch.CleanupRemoveOutput {
		t.Fatalf("result=%+v err=%v", result, err)
	}
	if backend.files[4] == nil {
		t.Fatal("failed exact cleanup lost its output")
	}
	for _, id := range ids {
		if backend.files[id] == nil {
			t.Fatalf("original %d removed", id)
		}
	}
}

func TestExecuteOpenFailureKeepsBatchPrimaryAndOriginals(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil)}
	backend.openErrors[ids[1]] = errOpen
	result, err := Execute(store, ids, mergeLimits(2))
	if !errors.Is(err, errOpen) || len(result.Batches) != 1 || result.Batches[0].Receipt.Phase != batch.PhaseNoOutputAttempt {
		t.Fatalf("result=%+v err=%v", result, err)
	}
	for _, id := range ids {
		if backend.files[id] == nil {
			t.Fatalf("original %d removed", id)
		}
	}
}

func TestExecuteZeroEntryCapAllowsOnlyEmptyRuns(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil)}
	limits := mergeLimits(2)
	limits.MaxEntries = 0
	if result, err := Execute(store, ids, limits); err != nil || !result.FinalVerified || result.Entries != 0 {
		t.Fatalf("result=%+v err=%v", result, err)
	}
}

func TestExecutePreflightAndBoundaryRefusals(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	start := len(backend.events)
	if _, err := Execute(nil, nil, mergeLimits(2)); !errors.Is(err, ErrNilStore) {
		t.Fatalf("nil=%v", err)
	}
	if _, err := Execute(store, nil, mergeLimits(1)); !errors.Is(err, ErrInvalidLimits) {
		t.Fatalf("fan-in=%v", err)
	}
	tooWide := mergeLimits(uint64(maxInt()) + 1)
	if _, err := Execute(store, nil, tooWide); !errors.Is(err, ErrInvalidLimits) {
		t.Fatalf("too-wide fan-in=%v", err)
	}
	if _, err := Execute(store, []runstore.ID{0}, mergeLimits(2)); !errors.Is(err, ErrInvalidID) {
		t.Fatalf("zero=%v", err)
	}
	if _, err := Execute(store, []runstore.ID{1, 1}, mergeLimits(2)); !errors.Is(err, ErrInvalidID) {
		t.Fatalf("duplicate=%v", err)
	}
	if _, err := Execute(store, []runstore.ID{4, 1, 2}, mergeLimits(2)); !errors.Is(err, ErrInvalidID) {
		t.Fatalf("unissued=%v", err)
	}
	if len(backend.events) != start {
		t.Fatalf("refusal effects=%v", backend.events[start:])
	}
}

func TestExecuteResourceCapsAndAttemptFailure(t *testing.T) {
	for _, mode := range []string{"live-runs", "live-bytes", "create-unknown"} {
		t.Run(mode, func(t *testing.T) {
			backend := newMemoryBackend()
			store := makeStore(t, backend)
			ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil), makeRun(t, store, nil)}
			limits := mergeLimits(2)
			switch mode {
			case "live-runs":
				limits.MaxLiveTemporaryRuns = 1
			case "live-bytes":
				limits.MaxLiveTemporaryBytes = 1
			case "create-unknown":
				backend.createScripts[4] = createScript{outcome: runstore.CreateUnknown, create: true, err: errCreate}
			}
			before := store.Attempts()
			result, err := Execute(store, ids, limits)
			if mode == "create-unknown" {
				if !errors.Is(err, errCreate) || len(result.Unresolved) != 1 {
					t.Fatalf("unknown result=%+v err=%v", result, err)
				}
			} else if err == nil || (mode == "live-runs" && store.Attempts() != before+1) || (mode == "live-bytes" && store.Attempts() != before) {
				t.Fatalf("budget result=%+v err=%v attempts=%d", result, err, store.Attempts())
			}
			for _, id := range ids {
				if backend.files[id] == nil {
					t.Fatalf("original %d removed", id)
				}
			}
		})
	}
}

func TestExecuteAggregateBytesAndCleanupRefusal(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil)}
	backend.removeErrors[3] = []error{errRemove}
	limits := mergeLimits(2)
	limits.MaxOutputBytes = 1
	result, err := Execute(store, ids, limits)
	if !errors.Is(err, ErrOutputBudget) || !reflect.DeepEqual(result.RetryIDs, []runstore.ID{3}) || len(backend.removeCalls) != 1 {
		t.Fatalf("result=%+v calls=%v err=%v", result, backend.removeCalls, err)
	}
	for _, id := range ids {
		if backend.files[id] == nil {
			t.Fatalf("original %d removed", id)
		}
	}
}

func TestExecuteStoreAttemptQuotaPreflight(t *testing.T) {
	backend := newMemoryBackend()
	store, err := runstore.New(backend, runstore.Limits{Run: orderedrun.Limits{MaxRunBytes: 1 << 16, MaxEntries: 256, MaxKeyBytes: 512, MaxValueBytes: 1 << 14}, MaxAttempts: 2, MaxRuns: 8, MaxOpenReaders: 8, MaxRetainedBytes: 1 << 20})
	if err != nil {
		t.Fatal(err)
	}
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil)}
	attempts, events := store.Attempts(), len(backend.events)
	if _, err := Execute(store, ids, mergeLimits(2)); !errors.Is(err, ErrBatchBudget) || store.Attempts() != attempts || len(backend.events) != events {
		t.Fatalf("quota preflight err=%v", err)
	}
}

func FuzzMergePassesStableOrder(f *testing.F) {
	f.Add([]byte{5, 2, 9, 1, 7})
	f.Add([]byte{2, 2, 2, 2})
	f.Add([]byte{0, 1, 0, 1, 0, 1})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) < 2 {
			return
		}
		if len(data) > 12 {
			data = data[:12]
		}
		backend := newMemoryBackend()
		store := makeStore(t, backend)
		inputs := make([][]memtable.Entry, len(data))
		ids := make([]runstore.ID, len(data))
		for i, value := range data {
			inputs[i] = []memtable.Entry{internalEntry(t, "same", uint64(value%4+1), internalkey.KindValue, fmt.Sprintf("v-%d", i)), internalEntry(t, fmt.Sprintf("k-%02d", i), 1, internalkey.KindDeletion, "")}
			ids[i] = makeRun(t, store, inputs[i])
		}
		limits := mergeLimits(uint64(data[0]%5 + 2))
		result, err := Execute(store, ids, limits)
		if err != nil {
			t.Fatal(err)
		}
		all := make([]memtable.Entry, 0, len(data)*2)
		for _, input := range inputs {
			all = append(all, input...)
		}
		sort.SliceStable(all, func(i, j int) bool {
			c, e := internalkey.Compare(all[i].InternalKey, all[j].InternalKey)
			if e != nil {
				t.Fatal(e)
			}
			return c < 0
		})
		want := make([]memtable.Entry, 0, len(all))
		for _, entry := range all {
			if len(want) == 0 || !bytes.Equal(want[len(want)-1].InternalKey, entry.InternalKey) {
				want = append(want, entry)
			}
		}
		if got := readRun(t, store, result.FinalID); !sameEntries(got, want) {
			t.Fatal("output differs from independent stable model")
		}
	})
}

func TestExecuteCreatedFailedOutputCleanupAndOpenFailureAcrossPasses(t *testing.T) {
	t.Run("created-output-cleanup-refusal", func(t *testing.T) {
		backend := newMemoryBackend()
		store := makeStore(t, backend)
		ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil)}
		backend.createScripts[3] = createScript{outcome: runstore.CreateCreated, create: true, err: errCreate}
		backend.removeErrors[3] = []error{errRemove}
		result, err := Execute(store, ids, mergeLimits(2))
		if !errors.Is(err, errCreate) || !reflect.DeepEqual(result.RetryIDs, []runstore.ID{3}) {
			t.Fatalf("result=%+v err=%v", result, err)
		}
		if !reflect.DeepEqual(backend.removeCalls, []runstore.ID{3}) {
			t.Fatalf("cleanup calls=%v", backend.removeCalls)
		}
		for _, id := range ids {
			if backend.files[id] == nil {
				t.Fatalf("original %d removed", id)
			}
		}
	})
	t.Run("later-pass-open-failure", func(t *testing.T) {
		backend := newMemoryBackend()
		store := makeStore(t, backend)
		ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil), makeRun(t, store, nil)}
		backend.openErrors[4] = errOpen
		result, err := Execute(store, ids, mergeLimits(2))
		if !errors.Is(err, errOpen) || len(result.Batches) != 3 {
			t.Fatalf("result=%+v err=%v", result, err)
		}
		for _, id := range ids {
			if backend.files[id] == nil {
				t.Fatalf("original %d removed", id)
			}
		}
	})
}

func TestExecuteZeroAggregateLimitsRejectAtDocumentedStage(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil)}
	limits := mergeLimits(2)
	limits.MaxBatches = 0
	before := store.Attempts()
	if _, err := Execute(store, ids, limits); !errors.Is(err, ErrBatchBudget) || store.Attempts() != before {
		t.Fatalf("zero batch cap err=%v", err)
	}
	limits = mergeLimits(2)
	limits.MaxTemporaryRuns = 0
	if _, err := Execute(store, ids, limits); !errors.Is(err, ErrBatchBudget) || store.Attempts() != before {
		t.Fatalf("zero output cap err=%v", err)
	}
	limits = mergeLimits(2)
	limits.MaxLiveTemporaryRuns = 0
	if _, err := Execute(store, ids, limits); !errors.Is(err, ErrTemporaryRuns) || store.Attempts() != before {
		t.Fatalf("zero live-run cap err=%v", err)
	}
}

func TestCheckedAggregateHelpers(t *testing.T) {
	if got, ok := add(4, 5); !ok || got != 9 {
		t.Fatalf("add=%d %v", got, ok)
	}
	if _, ok := add(^uint64(0), 1); ok {
		t.Fatal("overflow accepted")
	}
	if _, _, ok := addCounters(^uint64(0), 1, 0, 0); ok {
		t.Fatal("entry overflow accepted")
	}
	if _, _, ok := addCounters(0, 0, ^uint64(0), 1); ok {
		t.Fatal("byte overflow accepted")
	}

	plan, err := schedule.Compose(5, 2)
	if err != nil {
		t.Fatal(err)
	}
	if got := scheduledBatchCount(plan); got != 6 {
		t.Fatalf("count=%d", got)
	}
}

func TestExecuteRejectsFutureIDThatWouldAliasScheduledOutput(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil), makeRun(t, store, nil)}
	attempts, events := store.Attempts(), len(backend.events)
	_, err := Execute(store, []runstore.ID{ids[0], ids[1], 4, ids[2]}, mergeLimits(2))
	if !errors.Is(err, ErrInvalidID) || store.Attempts() != attempts || len(backend.events) != events || len(backend.removeCalls) != 0 {
		t.Fatalf("future ID was not refused cleanly: err=%v events=%v removes=%v", err, backend.events[events:], backend.removeCalls)
	}
}

func TestExecuteCarriesBatchHandleCleanupEvidence(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{
		makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "a")}),
		makeRun(t, store, []memtable.Entry{internalEntry(t, "b", 1, internalkey.KindValue, "b")}),
	}
	backend.closeErrors[ids[0]] = errReaderClose
	result, err := Execute(store, ids, mergeLimits(2))
	if !errors.Is(err, errReaderClose) || len(result.Cleanup) != 1 || result.Cleanup[0].Kind != batch.CleanupReaderClose || result.Cleanup[0].ID != ids[0] {
		t.Fatalf("cleanup=%+v err=%v", result.Cleanup, err)
	}
	for _, id := range ids {
		if backend.files[id] == nil {
			t.Fatalf("original %d removed", id)
		}
	}
}

func TestExecuteFlattensFailedAdmissionCloseEvidenceExactlyOnce(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{
		makeRun(t, store, []memtable.Entry{internalEntry(t, "a", 1, internalkey.KindValue, "a")}),
		makeRun(t, store, []memtable.Entry{internalEntry(t, "b", 1, internalkey.KindValue, "b")}),
	}
	backend.openHandleErrors[ids[1]] = errOpen
	backend.closeErrors[ids[1]] = errReaderClose
	backend.closeErrors[ids[0]] = errClose
	backend.events = nil

	result, err := Execute(store, ids, mergeLimits(2))
	if err != errOpen || len(result.Batches) != 1 || len(result.Cleanup) != 2 {
		t.Fatalf("result=%+v err=%v", result, err)
	}
	wantBatch := []batch.CleanupFailure{
		{Kind: batch.CleanupReaderClose, ID: ids[1], Err: errReaderClose},
		{Kind: batch.CleanupReaderClose, ID: ids[0], Err: errClose},
	}
	wantFlattened := []CleanupFailure{
		{Kind: batch.CleanupReaderClose, ID: ids[1], Err: errReaderClose},
		{Kind: batch.CleanupReaderClose, ID: ids[0], Err: errClose},
	}
	if !reflect.DeepEqual(result.Cleanup, wantFlattened) || !reflect.DeepEqual(result.Batches[0].Receipt.Cleanup, wantBatch) {
		t.Fatalf("flattened cleanup=%+v batch cleanup=%+v, want %+v and %+v", result.Cleanup, result.Batches[0].Receipt.Cleanup, wantFlattened, wantBatch)
	}
	wantEvents := []string{
		fmt.Sprintf("open:%d", ids[0]), fmt.Sprintf("open:%d", ids[1]),
		fmt.Sprintf("close-reader:%d", ids[1]), fmt.Sprintf("close-reader:%d", ids[0]),
	}
	if !reflect.DeepEqual(backend.events, wantEvents) {
		t.Fatalf("callbacks=%v, want %v", backend.events, wantEvents)
	}
	for _, id := range ids {
		if backend.files[id] == nil {
			t.Fatalf("original %d removed", id)
		}
	}
}

func TestOutputReceiptAdmissionUsesOnlyNewCreatedAttemptID(t *testing.T) {
	valid := batch.Receipt{Phase: batch.PhaseOutputSealed, OutputAttempt: runstore.Attempt{ID: 3, Outcome: runstore.CreateCreated}, OutputRun: runstore.RunReceipt{ID: 3, Sealed: true}}
	if id, _, ok := sealedOutput(valid); !ok || id != 3 {
		t.Fatalf("valid output id=%d ok=%v", id, ok)
	}
	bad := valid
	bad.OutputRun.ID = 4
	if id, _, ok := sealedOutput(bad); ok {
		t.Fatalf("mismatched output id %d admitted", id)
	}
	bad = valid
	bad.OutputAttempt.Outcome = runstore.CreateUnknown
	if id, _, ok := sealedOutput(bad); ok {
		t.Fatalf("uncertain output id %d admitted", id)
	}
	if id, ok := confirmedCreatedID(valid, 2, []runstore.ID{1, 2}); !ok || id != 3 {
		t.Fatalf("cleanup ID=%d ok=%v", id, ok)
	}
	for _, receipt := range []batch.Receipt{
		{OutputAttempt: runstore.Attempt{ID: 0, Outcome: runstore.CreateCreated}},
		{OutputAttempt: runstore.Attempt{ID: 3, Outcome: runstore.CreateUnknown}},
		{OutputAttempt: runstore.Attempt{ID: 3, Outcome: runstore.CreateNoEffect}},
	} {
		if id, ok := confirmedCreatedID(receipt, 2, []runstore.ID{1, 2}); ok {
			t.Fatalf("unconfirmed cleanup ID %d", id)
		}
	}
	if id, ok := confirmedCreatedID(valid, 2, []runstore.ID{1, 3}); ok {
		t.Fatalf("original ID %d authorized cleanup", id)
	}
	if !isUnresolvedAttempt(runstore.Attempt{ID: 9, Outcome: runstore.CreateOutcome(91)}) || isUnresolvedAttempt(runstore.Attempt{ID: 9, Outcome: runstore.CreateNoEffect}) || isUnresolvedAttempt(runstore.Attempt{ID: 9, Outcome: runstore.CreateCreated}) {
		t.Fatal("attempt classification mismatch")
	}
}

func TestExecuteMalformedBatchReceiptsCannotWidenCleanupAuthority(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil)}
	fake := func(_ *runstore.Store, _ []runstore.ID, _ batch.Limits) (batch.Receipt, error) {
		return batch.Receipt{Phase: batch.PhaseOutputSealed,
			OutputAttempt: runstore.Attempt{ID: 3, Outcome: runstore.CreateCreated},
			OutputRun:     runstore.RunReceipt{ID: ids[0], Sealed: true}}, nil
	}
	result, err := executeWithBatch(store, ids, mergeLimits(2), fake)
	if !errors.Is(err, runstore.ErrRunUnsealed) || !reflect.DeepEqual(result.RetryIDs, []runstore.ID{3}) {
		t.Fatalf("mismatch result=%+v err=%v", result, err)
	}
	if len(backend.removeCalls) != 0 {
		t.Fatalf("executor used run receipt ID for cleanup: %v", backend.removeCalls)
	}
	for _, id := range ids {
		if backend.files[id] == nil {
			t.Fatalf("original %d removed", id)
		}
	}

	unknown := func(_ *runstore.Store, _ []runstore.ID, _ batch.Limits) (batch.Receipt, error) {
		return batch.Receipt{Phase: batch.PhaseOutputSealed,
			OutputAttempt: runstore.Attempt{ID: 3, Outcome: runstore.CreateUnknown},
			OutputRun:     runstore.RunReceipt{ID: 3, Sealed: true}}, nil
	}
	result, err = executeWithBatch(store, ids, mergeLimits(2), unknown)
	if !errors.Is(err, runstore.ErrRunUnsealed) || len(result.Unresolved) != 1 || len(backend.removeCalls) != 0 {
		t.Fatalf("unknown result=%+v err=%v removes=%v", result, err, backend.removeCalls)
	}
	if _, err := executeWithBatch(store, ids, mergeLimits(2), nil); !errors.Is(err, ErrNilBatchExecutor) {
		t.Fatalf("nil batch executor: %v", err)
	}
}

func TestExecuteMatchingOriginalReceiptCannotRetireOriginal(t *testing.T) {
	backend := newMemoryBackend()
	store := makeStore(t, backend)
	ids := []runstore.ID{makeRun(t, store, nil), makeRun(t, store, nil)}
	original := ids[0]
	fake := func(_ *runstore.Store, _ []runstore.ID, _ batch.Limits) (batch.Receipt, error) {
		return batch.Receipt{Phase: batch.PhaseOutputSealed,
			OutputAttempt: runstore.Attempt{ID: original, Outcome: runstore.CreateCreated},
			OutputRun:     runstore.RunReceipt{ID: original, Sealed: true}}, nil
	}
	result, err := executeWithBatch(store, ids, mergeLimits(2), fake)
	if !errors.Is(err, runstore.ErrRunUnsealed) || len(result.RetryIDs) != 0 || len(backend.removeCalls) != 0 {
		t.Fatalf("original receipt widened custody: result=%+v err=%v removes=%v", result, err, backend.removeCalls)
	}
	for _, id := range ids {
		if backend.files[id] == nil {
			t.Fatalf("original %d removed", id)
		}
	}
}
