package storageleveldbheldwalwriter

import (
	"bytes"
	"errors"
	"io"
	"reflect"
	"sync"
	"testing"
	"time"

	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbsequencespan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

const maxSequence = uint64(1<<56 - 1)

var errInjected = errors.New("injected WAL writer failure")

type memoryDevice struct {
	mu sync.Mutex

	working []byte
	durable []byte
	events  []string

	syncErr    error
	syncAfter  bool
	writeErr   error
	writeAfter bool
	blockNext  struct {
		entered chan struct{}
		release chan struct{}
	}
}

func newMemoryDevice(image []byte) *memoryDevice {
	owned := bytes.Clone(image)
	return &memoryDevice{working: owned, durable: bytes.Clone(owned)}
}

func (device *memoryDevice) ReadAt(destination []byte, offset int64) (int, error) {
	device.mu.Lock()
	defer device.mu.Unlock()
	device.events = append(device.events, "read")
	if offset < 0 {
		return 0, errors.New("negative offset")
	}
	if offset >= int64(len(device.working)) {
		return 0, io.EOF
	}
	n := copy(destination, device.working[offset:])
	if n < len(destination) {
		return n, io.EOF
	}
	return n, nil
}

func (device *memoryDevice) WriteAt(payload []byte, offset int64) (int, error) {
	device.mu.Lock()
	defer device.mu.Unlock()
	device.events = append(device.events, "write")
	if device.writeErr != nil && !device.writeAfter {
		return 0, device.writeErr
	}
	if offset < 0 || offset > int64(len(device.working)) {
		return 0, errors.New("invalid write offset")
	}
	end := int(offset) + len(payload)
	if end > len(device.working) {
		device.working = append(device.working, make([]byte, end-len(device.working))...)
	}
	copy(device.working[int(offset):end], payload)
	return len(payload), device.writeErr
}

func (device *memoryDevice) Truncate(size int64) error {
	device.mu.Lock()
	defer device.mu.Unlock()
	device.events = append(device.events, "truncate")
	if size < 0 || size > int64(len(device.working)) {
		return errors.New("invalid truncate size")
	}
	device.working = bytes.Clone(device.working[:size])
	return nil
}

func (device *memoryDevice) Sync() error {
	device.mu.Lock()
	device.events = append(device.events, "sync")
	block := device.blockNext.entered != nil
	entered, release := device.blockNext.entered, device.blockNext.release
	device.blockNext.entered, device.blockNext.release = nil, nil
	if device.syncErr != nil && !device.syncAfter {
		err := device.syncErr
		device.mu.Unlock()
		if block {
			close(entered)
			<-release
		}
		return err
	}
	if !block {
		device.durable = bytes.Clone(device.working)
		device.mu.Unlock()
		return device.syncErr
	}
	device.mu.Unlock()
	close(entered)
	<-release
	device.mu.Lock()
	device.durable = bytes.Clone(device.working)
	err := device.syncErr
	device.mu.Unlock()
	return err
}

func (device *memoryDevice) blockOneSync() (<-chan struct{}, chan<- struct{}) {
	device.mu.Lock()
	defer device.mu.Unlock()
	device.blockNext.entered = make(chan struct{})
	device.blockNext.release = make(chan struct{})
	return device.blockNext.entered, device.blockNext.release
}

func (device *memoryDevice) counts() (reads, writes, truncates, syncs int) {
	device.mu.Lock()
	defer device.mu.Unlock()
	for _, event := range device.events {
		switch event {
		case "read":
			reads++
		case "write":
			writes++
		case "truncate":
			truncates++
		case "sync":
			syncs++
		}
	}
	return reads, writes, truncates, syncs
}

func (device *memoryDevice) snapshot() (working, durable []byte) {
	device.mu.Lock()
	defer device.mu.Unlock()
	return bytes.Clone(device.working), bytes.Clone(device.durable)
}

func (device *memoryDevice) crash() {
	device.mu.Lock()
	defer device.mu.Unlock()
	device.working = bytes.Clone(device.durable)
}

func testLimits() storageleveldbwalfilerecovery.Limits {
	return storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 1 << 20, MaxOperations: 128, MaxFieldBytes: 1 << 16}
}

func batchFrame(t *testing.T, sequence uint64, operations ...storageleveldbwritebatch.Operation) []byte {
	t.Helper()
	payload, err := storageleveldbwritebatch.Encode(storageleveldbwritebatch.Batch{Sequence: sequence, Operations: operations}, 128, 1<<16)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func TestOpenRecoversLatestAndWritesTombstonesOverBaseline(t *testing.T) {
	baseline := batchFrame(t, 5,
		storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("old")},
		storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("other"), Value: []byte("kept")},
	)
	device := newMemoryDevice(baseline)
	writer, receipt, err := Open(device, int64(len(baseline)), 3, testLimits())
	if err != nil || receipt.Stage != storageleveldbwaltailrestore.StageReady || receipt.AppendOffset != int64(len(baseline)) {
		t.Fatalf("Open=(%+v,%v)", receipt, err)
	}
	if sequence, err := writer.LastSequence(); err != nil || sequence != 6 {
		t.Fatalf("initial LastSequence=%d err=%v", sequence, err)
	}
	old, err := writer.Get([]byte("k"))
	if err != nil || old.Kind != storagelsmversionedmemtable.ReadValue || old.Sequence != 5 || !bytes.Equal(old.Value, []byte("old")) {
		t.Fatalf("recovered read=%+v err=%v", old, err)
	}
	if receipt, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Delete, Key: []byte("k")}}); err != nil || receipt.Stage != storageleveldblogdurableappend.StageDurable {
		t.Fatalf("delete=(%+v,%v)", receipt, err)
	}
	deleted, err := writer.Get([]byte("k"))
	if err != nil || deleted.Kind != storagelsmversionedmemtable.ReadDeleted || deleted.Sequence != 7 {
		t.Fatalf("tombstone did not hide baseline: %+v err=%v", deleted, err)
	}
	kept, err := writer.Get([]byte("other"))
	if err != nil || kept.Kind != storagelsmversionedmemtable.ReadValue || kept.Sequence != 6 || !bytes.Equal(kept.Value, []byte("kept")) {
		t.Fatalf("unmodified baseline read=%+v err=%v", kept, err)
	}
	if _, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("fresh")}}); err != nil {
		t.Fatal(err)
	}
	fresh, err := writer.Get([]byte("k"))
	if err != nil || fresh.Kind != storagelsmversionedmemtable.ReadValue || fresh.Sequence != 8 || !bytes.Equal(fresh.Value, []byte("fresh")) {
		t.Fatalf("fresh read=%+v err=%v", fresh, err)
	}
	working, durable := device.snapshot()
	if !bytes.Equal(working, durable) {
		t.Fatal("successful WAL appends are not durable")
	}
	recovered, err := storageleveldbwalfilerecovery.Recover(bytes.NewReader(durable), int64(len(durable)), testLimits())
	if err != nil || !recovered.HasSequence || recovered.LastSequence != 8 {
		t.Fatalf("cold recovery=(%+v,%v)", recovered, err)
	}
}

func TestEmptyWriteIsNoOpAndDoesNotConsumeSequence(t *testing.T) {
	device := newMemoryDevice(nil)
	writer, _, err := Open(device, 0, 0, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	_, writesBefore, _, syncsBefore := device.counts()
	receipt, err := writer.Write(nil)
	_, writesAfter, _, syncsAfter := device.counts()
	if err != nil || receipt.Stage != storageleveldblogdurableappend.StageNoEffects || writesAfter != writesBefore || syncsAfter != syncsBefore {
		t.Fatalf("empty write=(%+v,%v) effects writes %d→%d syncs %d→%d", receipt, err, writesBefore, writesAfter, syncsBefore, syncsAfter)
	}
	if sequence, err := writer.LastSequence(); err != nil || sequence != 0 {
		t.Fatalf("empty write changed LastSequence=%d err=%v", sequence, err)
	}
	if _, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}}); err != nil {
		t.Fatal(err)
	}
	got, err := writer.Get([]byte("k"))
	if err != nil || got.Sequence != 1 || !bytes.Equal(got.Value, []byte("v")) {
		t.Fatalf("empty write consumed sequence: %+v %v", got, err)
	}
}

func TestOpenValidatesManifestBeforeEffectsAndSequenceExhaustionIsHealthy(t *testing.T) {
	device := newMemoryDevice(nil)
	if writer, receipt, err := Open(device, 0, maxSequence+1, testLimits()); writer != nil || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects || err != storageleveldbsequencespan.ErrFirstSequence {
		t.Fatalf("invalid manifest Open=(%v,%+v,%v)", writer, receipt, err)
	}
	if _, writes, truncates, syncs := device.counts(); writes != 0 || truncates != 0 || syncs != 0 {
		t.Fatalf("invalid manifest had effects: writes=%d truncate=%d sync=%d", writes, truncates, syncs)
	}
	writer, _, err := Open(device, 0, maxSequence, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Write(nil); err != nil {
		t.Fatalf("empty max-sequence write=%v", err)
	}
	beforeReads, beforeWrites, _, beforeSyncs := device.counts()
	_, err = writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}})
	if err != storageleveldbsequencespan.ErrFirstSequence {
		t.Fatalf("sequence exhaustion error=%v", err)
	}
	afterReads, afterWrites, _, afterSyncs := device.counts()
	if beforeReads != afterReads || beforeWrites != afterWrites || beforeSyncs != afterSyncs {
		t.Fatalf("sequence exhaustion had physical effects")
	}
	if _, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("ok")}}); err != storageleveldbsequencespan.ErrFirstSequence {
		t.Fatalf("preflight refusal poisoned writer: %v", err)
	}
}

func TestOpenWithBudgetRefusalReturnsNoWriterAndMutatesNothing(t *testing.T) {
	image := batchFrame(t, 3, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")})
	for name, test := range map[string]struct {
		budget storageleveldbwaltailrestore.Budget
		want   error
	}{
		"operation cap": {
			budget: storageleveldbwaltailrestore.Budget{MaxOperationsPerFile: 0, MaxRetainedEntries: 1},
			want:   storageleveldbwalfilerecovery.ErrEntryLimit,
		},
		"remaining retained cap": {
			budget: storageleveldbwaltailrestore.Budget{MaxOperationsPerFile: 1, MaxRetainedEntries: 0},
			want:   storageleveldbwaltailrestore.ErrRetainedEntryLimit,
		},
	} {
		t.Run(name, func(t *testing.T) {
			device := newMemoryDevice(image)
			writer, receipt, err := OpenWithBudget(device, int64(len(image)), 0, testLimits(), test.budget)
			if writer != nil || err != test.want || receipt != (storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}) {
				t.Fatalf("OpenWithBudget refusal=(%v,%+v,%v), want %v", writer, receipt, err, test.want)
			}
			working, durable := device.snapshot()
			if !bytes.Equal(working, image) || !bytes.Equal(durable, image) {
				t.Fatal("budget refusal changed the WAL bytes")
			}
			if reads, writes, truncates, syncs := device.counts(); reads == 0 || writes != 0 || truncates != 0 || syncs != 0 {
				t.Fatalf("budget refusal effects reads/writes/truncate/sync=%d/%d/%d/%d", reads, writes, truncates, syncs)
			}
		})
	}
}

func TestOpenWithBudgetZeroAdmitsEmptyAndPreservesManifestPreflight(t *testing.T) {
	for name, image := range map[string][]byte{
		"empty file":  nil,
		"empty batch": batchFrame(t, 0),
	} {
		t.Run(name, func(t *testing.T) {
			device := newMemoryDevice(image)
			writer, receipt, err := OpenWithBudget(device, int64(len(image)), 0, testLimits(), storageleveldbwaltailrestore.Budget{})
			if err != nil || writer == nil || receipt != (storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageReady, AppendOffset: int64(len(image))}) {
				t.Fatalf("zero-budget OpenWithBudget=(%v,%+v,%v)", writer, receipt, err)
			}
			if reads, writes, truncates, syncs := device.counts(); writes != 0 || truncates != 0 || syncs != 1 {
				t.Fatalf("empty admitted effects=%d/%d/%d/%d", reads, writes, truncates, syncs)
			}
		})
	}

	device := newMemoryDevice(nil)
	writer, receipt, err := OpenWithBudget(device, 0, maxSequence+1, testLimits(), storageleveldbwaltailrestore.Budget{})
	if writer != nil || receipt.Stage != storageleveldbwaltailrestore.StageNoEffects || err != storageleveldbsequencespan.ErrFirstSequence {
		t.Fatalf("manifest admission order=(%v,%+v,%v)", writer, receipt, err)
	}
	if reads, writes, truncates, syncs := device.counts(); reads != 0 || writes != 0 || truncates != 0 || syncs != 0 {
		t.Fatalf("invalid manifest caused effects=%d/%d/%d/%d", reads, writes, truncates, syncs)
	}
}

func TestOpenWithBudgetAdmittedStateMatchesLegacyOpen(t *testing.T) {
	image := batchFrame(t, 4, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("same"), Value: []byte("value")})
	legacy, legacyReceipt, err := Open(newMemoryDevice(image), int64(len(image)), 4, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	bounded, boundedReceipt, err := OpenWithBudget(newMemoryDevice(image), int64(len(image)), 4, testLimits(), storageleveldbwaltailrestore.Budget{MaxOperationsPerFile: 1, MaxRetainedEntries: 1})
	if err != nil || boundedReceipt != legacyReceipt || boundedReceipt.Stage != storageleveldbwaltailrestore.StageReady {
		t.Fatalf("bounded-open receipt=(%+v,%v), legacy=%+v", boundedReceipt, err, legacyReceipt)
	}
	left, err := legacy.Get([]byte("same"))
	if err != nil {
		t.Fatal(err)
	}
	right, err := bounded.Get([]byte("same"))
	if err != nil || !reflect.DeepEqual(left, right) {
		t.Fatalf("open states differ: legacy=%+v bounded=%+v err=%v", left, right, err)
	}
}

func FuzzOpenWithBudget(f *testing.F) {
	f.Add(uint8(0), uint8(0))
	f.Add(uint8(1), uint8(1))
	f.Add(uint8(5), uint8(4))
	f.Fuzz(func(t *testing.T, rawOperations, rawBudget uint8) {
		operationsCount := int(rawOperations % 6)
		budgetCount := uint64(rawBudget % 7)
		operations := make([]storageleveldbwritebatch.Operation, operationsCount)
		for index := range operations {
			operations[index] = storageleveldbwritebatch.Operation{
				Kind: storageleveldbwritebatch.Put, Key: []byte{byte('a' + index)}, Value: []byte{byte(index)},
			}
		}
		image := batchFrame(t, 7, operations...)
		device := newMemoryDevice(image)
		writer, receipt, err := OpenWithBudget(device, int64(len(image)), 0, testLimits(), storageleveldbwaltailrestore.Budget{
			MaxOperationsPerFile: budgetCount,
			MaxRetainedEntries:   uint64(operationsCount),
		})
		if uint64(operationsCount) > budgetCount {
			if writer != nil || err != storageleveldbwalfilerecovery.ErrEntryLimit || receipt != (storageleveldbwaltailrestore.Receipt{Stage: storageleveldbwaltailrestore.StageNoEffects}) {
				t.Fatalf("over operation budget=(%v,%+v,%v)", writer, receipt, err)
			}
			if reads, writes, truncates, syncs := device.counts(); writes != 0 || truncates != 0 || syncs != 0 {
				t.Fatalf("over-budget effects=%d/%d/%d/%d", reads, writes, truncates, syncs)
			}
			return
		}
		if err != nil || writer == nil || receipt.Stage != storageleveldbwaltailrestore.StageReady {
			t.Fatalf("within operation budget=(%v,%+v,%v)", writer, receipt, err)
		}
	})
}

func TestUncertainSyncKeepsOldViewPoisonsWriterAndColdReopensDurableBatch(t *testing.T) {
	baseline := batchFrame(t, 9, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("old")})
	device := newMemoryDevice(baseline)
	writer, _, err := Open(device, int64(len(baseline)), 9, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	device.mu.Lock()
	device.syncErr = errInjected
	device.syncAfter = true
	device.mu.Unlock()
	receipt, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("new")}})
	if err != errInjected || receipt.Stage != storageleveldblogdurableappend.StageSyncUncertain {
		t.Fatalf("uncertain write=(%+v,%v)", receipt, err)
	}
	old, err := writer.Get([]byte("k"))
	if err != nil || old.Sequence != 9 || !bytes.Equal(old.Value, []byte("old")) {
		t.Fatalf("unacknowledged value became visible: %+v %v", old, err)
	}
	if sequence, err := writer.LastSequence(); err != nil || sequence != 9 {
		t.Fatalf("unacknowledged LastSequence=%d err=%v, want 9", sequence, err)
	}
	_, beforeWrites, _, beforeSyncs := device.counts()
	_, err = writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("other"), Value: []byte("blocked")}})
	var poisoned *PoisonedWriterError
	if !errors.As(err, &poisoned) || !errors.Is(err, ErrWriterPoisoned) || errors.Unwrap(err) != errInjected {
		t.Fatalf("later write did not retain sticky cause: %v", err)
	}
	_, afterWrites, _, afterSyncs := device.counts()
	if beforeWrites != afterWrites || beforeSyncs != afterSyncs {
		t.Fatal("poisoned writer performed additional physical effects")
	}
	device.crash()
	device.mu.Lock()
	device.syncErr = nil
	device.syncAfter = false
	device.mu.Unlock()
	durable, _ := device.snapshot()
	reopened, reopenReceipt, err := Open(device, int64(len(durable)), 9, testLimits())
	if err != nil || reopenReceipt.Stage != storageleveldbwaltailrestore.StageReady {
		t.Fatalf("cold reopen=(%+v,%v)", reopenReceipt, err)
	}
	newValue, err := reopened.Get([]byte("k"))
	if err != nil || newValue.Sequence != 10 || !bytes.Equal(newValue.Value, []byte("new")) {
		t.Fatalf("cold durable value=%+v err=%v", newValue, err)
	}
	if sequence, err := reopened.LastSequence(); err != nil || sequence != 10 {
		t.Fatalf("cold reopen LastSequence=%d err=%v, want 10", sequence, err)
	}
}

func TestReadersFinishOnOldViewWhileSyncBlocksAndWritersGetDisjointSequences(t *testing.T) {
	baseline := batchFrame(t, 4, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("base"), Value: []byte("old")})
	device := newMemoryDevice(baseline)
	writer, _, err := Open(device, int64(len(baseline)), 4, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	entered, release := device.blockOneSync()
	type writeResult struct {
		key     string
		receipt storageleveldblogdurableappend.Receipt
		err     error
	}
	firstDone := make(chan writeResult, 1)
	go func() {
		receipt, err := writer.Write([]storageleveldbwritebatch.Operation{
			{Kind: storageleveldbwritebatch.Put, Key: []byte("first-a"), Value: []byte("a")},
			{Kind: storageleveldbwritebatch.Put, Key: []byte("first-b"), Value: []byte("b")},
		})
		firstDone <- writeResult{key: "first", receipt: receipt, err: err}
	}()
	<-entered
	type readResult struct {
		value storagelsmversionedmemtable.ReadResult
		err   error
	}
	readDone := make(chan readResult, 1)
	go func() {
		value, err := writer.Get([]byte("base"))
		readDone <- readResult{value: value, err: err}
	}()
	var old storagelsmversionedmemtable.ReadResult
	select {
	case result := <-readDone:
		old = result.value
		if result.err != nil || old.Sequence != 4 || !bytes.Equal(old.Value, []byte("old")) {
			t.Fatalf("reader observed wrong state during Sync: %+v %v", old, result.err)
		}
	case <-time.After(time.Second):
		close(release)
		t.Fatal("reader blocked behind a pending Sync")
	}
	sequenceDone := make(chan uint64, 1)
	go func() {
		sequence, err := writer.LastSequence()
		if err == nil {
			sequenceDone <- sequence
		} else {
			sequenceDone <- ^uint64(0)
		}
	}()
	select {
	case sequence := <-sequenceDone:
		if sequence != 4 {
			t.Fatalf("LastSequence during Sync=%d, want 4", sequence)
		}
	case <-time.After(time.Second):
		close(release)
		t.Fatal("LastSequence blocked behind pending Sync")
	}
	_, writesAtBlockedSync, _, _ := device.counts()
	if writesAtBlockedSync != 1 {
		t.Fatalf("first append made %d WriteAt calls", writesAtBlockedSync)
	}
	queuedStarted := make(chan string, 2)
	queuedDone := make(chan writeResult, 2)
	for _, key := range []string{"queued-c", "queued-d"} {
		key := key
		go func() {
			queuedStarted <- key
			receipt, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte(key), Value: []byte(key)}})
			queuedDone <- writeResult{key: key, receipt: receipt, err: err}
		}()
	}
	<-queuedStarted
	<-queuedStarted
	time.Sleep(10 * time.Millisecond)
	_, stillOneWrite, _, _ := device.counts()
	if stillOneWrite != 1 {
		t.Fatalf("queued writer reached device before first Sync: %d writes", stillOneWrite)
	}
	close(release)
	results := []writeResult{<-firstDone, <-queuedDone, <-queuedDone}
	for _, result := range results {
		if result.err != nil || result.receipt.Stage != storageleveldblogdurableappend.StageDurable {
			t.Fatalf("write %s=(%+v,%v)", result.key, result.receipt, result.err)
		}
	}
	sequences := make(map[uint64]bool)
	for key, sequence := range map[string]uint64{"first-a": 5, "first-b": 6} {
		result, err := writer.Get([]byte(key))
		if err != nil || result.Sequence != sequence {
			t.Fatalf("first transaction %s=(%+v,%v), want %d", key, result, err, sequence)
		}
		sequences[result.Sequence] = true
	}
	for _, key := range []string{"queued-c", "queued-d"} {
		result, err := writer.Get([]byte(key))
		if err != nil || (result.Sequence != 7 && result.Sequence != 8) {
			t.Fatalf("queued transaction %s=(%+v,%v)", key, result, err)
		}
		sequences[result.Sequence] = true
	}
	if !reflect.DeepEqual(sequences, map[uint64]bool{5: true, 6: true, 7: true, 8: true}) {
		t.Fatalf("writer sequences=%v", sequences)
	}
	if sequence, err := writer.LastSequence(); err != nil || sequence != 8 {
		t.Fatalf("published LastSequence=%d err=%v", sequence, err)
	}
	working, durable := device.snapshot()
	if !bytes.Equal(working, durable) {
		t.Fatal("queued writes were not durable")
	}
	recovered, err := storageleveldbwalfilerecovery.Recover(bytes.NewReader(durable), int64(len(durable)), testLimits())
	if err != nil || recovered.LastSequence != 8 {
		t.Fatalf("cold recovery=(%+v,%v)", recovered, err)
	}
}

func TestWriteAttemptPoisonsWithoutPublishingOldValue(t *testing.T) {
	baseline := batchFrame(t, 10, storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("old")})
	device := newMemoryDevice(baseline)
	writer, _, err := Open(device, int64(len(baseline)), 10, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	device.mu.Lock()
	device.writeErr = errInjected
	device.mu.Unlock()
	receipt, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("new")}})
	if err != errInjected || receipt.Stage != storageleveldblogdurableappend.StageWriteAttempted || receipt.End != 0 {
		t.Fatalf("failed physical append=(%+v,%v)", receipt, err)
	}
	old, err := writer.Get([]byte("k"))
	if err != nil || old.Sequence != 10 || !bytes.Equal(old.Value, []byte("old")) {
		t.Fatalf("uncertain write became visible: %+v %v", old, err)
	}
	_, writesBefore, _, syncsBefore := device.counts()
	if _, err := writer.Write(nil); !errors.Is(err, ErrWriterPoisoned) || errors.Unwrap(err) != errInjected {
		t.Fatalf("poisoned empty write=%v", err)
	}
	_, writesAfter, _, syncsAfter := device.counts()
	if writesBefore != writesAfter || syncsBefore != syncsAfter {
		t.Fatal("poisoned writer made additional physical effects")
	}
}

func TestInstallInvariantFailurePoisonsAfterDurableAppend(t *testing.T) {
	device := newMemoryDevice(nil)
	writer, _, err := Open(device, 0, 0, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	writer.active = nil // Exercise the defensive post-ack publication boundary.
	receipt, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}})
	if err != storagelsmversionedmemtable.ErrNilMemtable || receipt.Stage != storageleveldblogdurableappend.StageDurable {
		t.Fatalf("invalid active owner=(%+v,%v)", receipt, err)
	}
	if writer.poisoned == nil || writer.poisoned.Unwrap() != storagelsmversionedmemtable.ErrNilMemtable {
		t.Fatal("post-ack publication failure was not sticky")
	}
	_, writesBefore, _, syncsBefore := device.counts()
	if _, err := writer.Write(nil); !errors.Is(err, ErrWriterPoisoned) {
		t.Fatalf("post-ack poisoned write=%v", err)
	}
	_, writesAfter, _, syncsAfter := device.counts()
	if writesBefore != writesAfter || syncsBefore != syncsAfter {
		t.Fatal("post-ack poisoned writer made additional effects")
	}
}

func TestNilAndUninitializedWritersAndOpenFailure(t *testing.T) {
	var nilWriter *Writer
	if _, err := nilWriter.Get([]byte("k")); err != ErrNilWriter {
		t.Fatalf("nil Get=%v", err)
	}
	if sequence, err := nilWriter.LastSequence(); sequence != 0 || err != ErrNilWriter {
		t.Fatalf("nil LastSequence=%d err=%v", sequence, err)
	}
	if receipt, err := nilWriter.Write(nil); err != ErrNilWriter || receipt.Stage != storageleveldblogdurableappend.StageNoEffects {
		t.Fatalf("nil empty Write=(%+v,%v)", receipt, err)
	}
	var zero Writer
	if _, err := zero.Get([]byte("k")); err != ErrUninitializedWriter {
		t.Fatalf("zero Get=%v", err)
	}
	if sequence, err := zero.LastSequence(); sequence != 0 || err != ErrUninitializedWriter {
		t.Fatalf("zero LastSequence=%d err=%v", sequence, err)
	}
	if receipt, err := zero.Write(nil); err != ErrUninitializedWriter || receipt.Stage != storageleveldblogdurableappend.StageNoEffects {
		t.Fatalf("zero empty Write=(%+v,%v)", receipt, err)
	}

	device := newMemoryDevice(nil)
	device.mu.Lock()
	device.syncErr = errInjected
	device.syncAfter = true
	device.mu.Unlock()
	writer, receipt, err := Open(device, 0, 0, testLimits())
	if writer != nil || err != errInjected || receipt.Stage != storageleveldbwaltailrestore.StageSyncUncertain {
		t.Fatalf("failed Open=(%v,%+v,%v)", writer, receipt, err)
	}
}

func TestReadErrorAndPreparationRefusalDoNotPoison(t *testing.T) {
	device := newMemoryDevice(nil)
	limits := testLimits()
	limits.MaxOperations = 0
	writer, _, err := Open(device, 0, 0, limits)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := writer.Get(make([]byte, 1<<16)); err == nil {
		t.Fatal("oversized read key was accepted")
	}
	beforeReads, beforeWrites, beforeTruncates, beforeSyncs := device.counts()
	if _, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}}); err != storageleveldbwritebatch.ErrTooManyOperations {
		t.Fatalf("preparation error=%v", err)
	}
	if _, err := writer.Write(nil); err != nil {
		t.Fatalf("preflight refusal poisoned owner: %v", err)
	}
	afterReads, afterWrites, afterTruncates, afterSyncs := device.counts()
	if beforeReads != afterReads || beforeWrites != afterWrites || beforeTruncates != afterTruncates || beforeSyncs != afterSyncs {
		t.Fatalf("read/preflight refusal added physical effects")
	}
}

func TestPoisonedErrorFormatsOriginalCause(t *testing.T) {
	got := (&PoisonedWriterError{cause: errInjected}).Error()
	if got == "" || !errors.Is(&PoisonedWriterError{cause: errInjected}, errInjected) {
		t.Fatalf("poisoned error did not expose cause: %q", got)
	}
}

func FuzzHeldWriterRoundTrips(f *testing.F) {
	f.Add([]byte("k"), []byte("value"), uint64(2))
	f.Add([]byte{0, 0xff}, []byte{}, uint64(0))
	f.Fuzz(func(t *testing.T, key, value []byte, manifest uint64) {
		if len(key) > 1024 || len(value) > 1024 || manifest > maxSequence-1 {
			t.Skip()
		}
		device := newMemoryDevice(nil)
		writer, _, err := Open(device, 0, manifest, testLimits())
		if err != nil {
			t.Fatal(err)
		}
		if _, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: key, Value: value}}); err != nil {
			t.Fatal(err)
		}
		got, err := writer.Get(key)
		if err != nil || got.Kind != storagelsmversionedmemtable.ReadValue || got.Sequence != manifest+1 || !bytes.Equal(got.Value, value) {
			t.Fatalf("held read=(%+v,%v)", got, err)
		}
	})
}

var _ Device = (*memoryDevice)(nil)
var _ io.ReaderAt = (*memoryDevice)(nil)
var _ io.WriterAt = (*memoryDevice)(nil)

func TestFreezeRunsRetainsRecoveredAndActiveDetachedSegments(t *testing.T) {
	baseline := batchFrame(t, 4,
		storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("recovered-a"), Value: []byte("base-a")},
		storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: []byte("recovered-b"), Value: []byte("base-b")},
	)
	device := newMemoryDevice(baseline)
	writer, _, err := Open(device, int64(len(baseline)), 0, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	first, err := writer.FreezeRuns()
	if err != nil {
		t.Fatal(err)
	}
	if first.Recovered.Len() != 2 || first.Active.Len() != 0 || first.LastSequence != 5 {
		t.Fatalf("first snapshot recovered=%d active=%d cutoff=%d", first.Recovered.Len(), first.Active.Len(), first.LastSequence)
	}
	if _, err := writer.Write([]storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Put, Key: []byte("active-a"), Value: []byte("live-a")},
		{Kind: storageleveldbwritebatch.Delete, Key: []byte("recovered-a")},
	}); err != nil {
		t.Fatal(err)
	}
	second, err := writer.FreezeRuns()
	if err != nil {
		t.Fatal(err)
	}
	if second.Recovered.Len() != 2 || second.Active.Len() != 2 || second.LastSequence != 7 {
		t.Fatalf("second snapshot recovered=%d active=%d cutoff=%d", second.Recovered.Len(), second.Active.Len(), second.LastSequence)
	}
	if first.Active.Len() != 0 || first.Recovered.Len() != 2 || first.LastSequence != 5 {
		t.Fatalf("later write mutated first snapshot: %+v", first)
	}
	repeated, err := writer.FreezeRuns()
	if err != nil || !reflect.DeepEqual(repeated, second) {
		t.Fatalf("repeated snapshot=%+v err=%v, want identical %+v", repeated, err, second)
	}
	if _, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("active-b"), Value: []byte("live-b")}}); err != nil {
		t.Fatal(err)
	}
	third, err := writer.FreezeRuns()
	if err != nil {
		t.Fatal(err)
	}
	if third.Active.Len() != 3 || third.LastSequence != 8 || second.Active.Len() != 2 || second.LastSequence != 7 {
		t.Fatalf("snapshots changed across later write: second=%+v third=%+v", second, third)
	}
	entry, ok := second.Active.EntryAt(0)
	if !ok || !bytes.Equal(entry.Value, []byte("live-a")) {
		t.Fatalf("detached active entry=%+v ok=%v", entry, ok)
	}
}

func TestFreezeRunsDrainsCompetingWriteAndCapturesItsAcknowledgedBatch(t *testing.T) {
	device := newMemoryDevice(nil)
	writer, _, err := Open(device, 0, 0, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	entered, release := device.blockOneSync()
	writeDone := make(chan error, 1)
	go func() {
		_, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("pending"), Value: []byte("acknowledged")}})
		writeDone <- err
	}()
	<-entered
	snapshotDone := make(chan struct {
		snapshot FrozenRuns
		err      error
	}, 1)
	go func() {
		snapshot, err := writer.FreezeRuns()
		snapshotDone <- struct {
			snapshot FrozenRuns
			err      error
		}{snapshot: snapshot, err: err}
	}()
	select {
	case got := <-snapshotDone:
		close(release)
		t.Fatalf("FreezeRuns returned during physical Sync: %+v err=%v", got.snapshot, got.err)
	case <-time.After(25 * time.Millisecond):
	}
	close(release)
	if err := <-writeDone; err != nil {
		t.Fatal(err)
	}
	got := <-snapshotDone
	if got.err != nil || got.snapshot.Recovered.Len() != 0 || got.snapshot.Active.Len() != 1 || got.snapshot.LastSequence != 1 {
		t.Fatalf("snapshot after writer drain=%+v err=%v", got.snapshot, got.err)
	}
	entry, ok := got.snapshot.Active.EntryAt(0)
	if !ok || !bytes.Equal(entry.Value, []byte("acknowledged")) {
		t.Fatalf("captured entry=%+v ok=%v", entry, ok)
	}
}

func TestFreezeRunsRefusesNilUninitializedAndPoisonedWriters(t *testing.T) {
	var nilWriter *Writer
	if snapshot, err := nilWriter.FreezeRuns(); !reflect.DeepEqual(snapshot, FrozenRuns{}) || err != ErrNilWriter {
		t.Fatalf("nil FreezeRuns=(%+v,%v)", snapshot, err)
	}
	if snapshot, err := (&Writer{}).FreezeRuns(); !reflect.DeepEqual(snapshot, FrozenRuns{}) || err != ErrUninitializedWriter {
		t.Fatalf("uninitialized FreezeRuns=(%+v,%v)", snapshot, err)
	}

	device := newMemoryDevice(nil)
	writer, _, err := Open(device, 0, 0, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	device.mu.Lock()
	device.syncErr = errInjected
	device.mu.Unlock()
	if _, err := writer.Write([]storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("poison"), Value: []byte("x")}}); err != errInjected {
		t.Fatalf("first poisoned write=%v, want exact raw error", err)
	}
	if snapshot, err := writer.FreezeRuns(); !reflect.DeepEqual(snapshot, FrozenRuns{}) || !errors.Is(err, ErrWriterPoisoned) || errors.Unwrap(err) != errInjected {
		t.Fatalf("poisoned FreezeRuns=(%+v,%v), want zero and retained poison", snapshot, err)
	}
}
