package storageleveldbheldmanifestwriter

import (
	"bytes"
	"errors"
	"math"
	"reflect"
	"sync"
	"testing"

	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogrecordplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

var errDevice = errors.New("manifest device refused")

type writeCall struct {
	offset int64
	bytes  []byte
	seq    uint64
}

type memoryDevice struct {
	mu         sync.Mutex
	working    []byte
	durable    []byte
	writes     []writeCall
	syncSeqs   []uint64
	lastSeq    uint64
	writeErr   error
	writeMode  string
	syncErr    error
	syncAfter  bool
	syncCalls  int
	writeCalls int
}

type valueDevice struct{}

func (valueDevice) WriteAt(source []byte, _ int64) (int, error) { return len(source), nil }
func (valueDevice) Sync() error                                 { return nil }

func (device *memoryDevice) WriteAt(source []byte, offset int64) (int, error) {
	device.mu.Lock()
	defer device.mu.Unlock()
	device.writeCalls++
	if offset < 0 || offset > math.MaxInt64-int64(len(source)) {
		return 0, errors.New("invalid offset")
	}
	fragment, _, decodeErr := storageleveldblogfragment.Decode(offset%storageleveldblogfragment.BlockBytes, source)
	sequence := uint64(0)
	if decodeErr == nil && fragment.Type == storageleveldblogfragment.Full {
		edit, err := storageleveldbversionedit.Decode(fragment.Payload, 16, 256)
		if err == nil && edit.LastSequence.Present {
			sequence = edit.LastSequence.Value
		}
	}
	if sequence != 0 {
		device.lastSeq = sequence
	}
	call := writeCall{offset: offset, bytes: bytes.Clone(source), seq: sequence}
	device.writes = append(device.writes, call)
	n := len(source)
	if device.writeErr != nil && device.writeMode == "partial" {
		n--
	}
	if int64(len(device.working)) < offset+int64(n) {
		device.working = append(device.working, make([]byte, int(offset)+n-len(device.working))...)
	}
	copy(device.working[int(offset):int(offset)+n], source[:n])
	if device.writeErr != nil {
		return n, device.writeErr
	}
	return n, nil
}

func (device *memoryDevice) Sync() error {
	device.mu.Lock()
	defer device.mu.Unlock()
	device.syncCalls++
	device.syncSeqs = append(device.syncSeqs, device.lastSeq)
	if device.syncErr == nil || device.syncAfter {
		device.durable = bytes.Clone(device.working)
	}
	return device.syncErr
}

func limits() Limits { return Limits{MaxRecordBytes: 1024, MaxEntries: 8, MaxFieldBytes: 256} }

func oneSequence(sequence uint64) storageleveldbversionedit.Edit {
	return storageleveldbversionedit.Edit{LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: sequence}}
}

func TestOpenValidatesBorrowedDeviceOffsetAndBudgets(t *testing.T) {
	var typedNil *memoryDevice
	if writer, err := Open(typedNil, 0, limits()); writer != nil || err != ErrNilDevice {
		t.Fatalf("typed nil Open=(%v,%v)", writer, err)
	}
	device := &memoryDevice{}
	writer, err := Open(device, 0, limits())
	if err != nil {
		t.Fatal(err)
	}
	if writer.Poisoned() != nil {
		t.Fatalf("healthy owner reported typed-nil poison: %#v", writer.Poisoned())
	}
	if valueWriter, err := Open(valueDevice{}, 0, limits()); err != nil || valueWriter == nil {
		t.Fatalf("nonpointer device Open=(%v,%v)", valueWriter, err)
	}
	if writer, err := Open(device, -1, limits()); writer != nil || err == nil {
		t.Fatalf("negative offset Open=(%v,%v)", writer, err)
	}
	badEntries := limits()
	badEntries.MaxEntries = -1
	if writer, err := Open(device, 0, badEntries); writer != nil || err != storageleveldbversionedit.ErrInvalidEntryLimit {
		t.Fatalf("negative entry budget=(%v,%v)", writer, err)
	}
	badBytes := limits()
	badBytes.MaxRecordBytes = -1
	if writer, err := Open(device, 0, badBytes); writer != nil || err != storageleveldbversionedit.ErrInvalidRecordLimit {
		t.Fatalf("negative record budget=(%v,%v)", writer, err)
	}
}

func TestAppendCrossesPhysicalBlockAndAdvancesOnlyAfterSync(t *testing.T) {
	device := &memoryDevice{}
	start := int64(storageleveldblogfragment.BlockBytes - 8)
	writer, err := Open(device, start, limits())
	if err != nil {
		t.Fatal(err)
	}
	receipt, err := writer.Append(storageleveldbversionedit.Edit{
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 5},
	})
	if err != nil {
		t.Fatal(err)
	}
	if receipt.Progress.Stage != storageleveldblogdurableappend.StageDurable || receipt.PriorEnd != start || receipt.AcknowledgedEnd != receipt.Progress.End || writer.End() != receipt.Progress.End {
		t.Fatalf("receipt=%+v end=%d", receipt, writer.End())
	}
	if len(device.writes) != 2 || device.writes[0].offset != start || device.writes[1].offset != int64(storageleveldblogfragment.BlockBytes) || device.syncCalls != 1 {
		t.Fatalf("cross-block writes=%+v syncs=%d", device.writes, device.syncCalls)
	}
	first, _, err := storageleveldblogfragment.Decode(start%storageleveldblogfragment.BlockBytes, device.writes[0].bytes)
	if err != nil || first.Type != storageleveldblogfragment.First {
		t.Fatalf("first fragment=%+v err=%v", first, err)
	}
	last, _, err := storageleveldblogfragment.Decode(0, device.writes[1].bytes)
	if err != nil || last.Type != storageleveldblogfragment.Last {
		t.Fatalf("last fragment=%+v err=%v", last, err)
	}
}

func TestEntryBudgetRefusalHasNoEffectsAndLeavesOwnerHealthy(t *testing.T) {
	device := &memoryDevice{}
	bounded := limits()
	bounded.MaxEntries = 1
	writer, err := Open(device, 0, bounded)
	if err != nil {
		t.Fatal(err)
	}
	tooMany := storageleveldbversionedit.Edit{
		LogNumber:    storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
		LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: 4},
	}
	receipt, err := writer.Append(tooMany)
	if err != storageleveldbversionedit.ErrTooManyEntries || receipt.Progress.Stage != storageleveldblogdurableappend.StageNoEffects || receipt.Poisoned {
		t.Fatalf("over-budget append=(%+v,%v)", receipt, err)
	}
	if device.writeCalls != 0 || device.syncCalls != 0 || writer.End() != 0 || writer.Poisoned() != nil {
		t.Fatalf("refusal changed state: writes=%d syncs=%d end=%d poison=%v", device.writeCalls, device.syncCalls, writer.End(), writer.Poisoned())
	}
	if _, err := writer.Append(oneSequence(4)); err != nil {
		t.Fatalf("valid append after preflight refusal: %v", err)
	}

	duplicateDevice := &memoryDevice{}
	duplicateWriter, err := Open(duplicateDevice, 0, bounded)
	if err != nil {
		t.Fatal(err)
	}
	duplicateDeletes := storageleveldbversionedit.Edit{DeletedFiles: []storageleveldbversionedit.DeletedFile{{Level: 0, Number: 1}, {Level: 0, Number: 1}}}
	if _, err := duplicateWriter.Append(duplicateDeletes); err != storageleveldbversionedit.ErrTooManyEntries {
		t.Fatalf("duplicate supplied entries bypassed budget: %v", err)
	}
	if duplicateDevice.writeCalls != 0 || duplicateDevice.syncCalls != 0 {
		t.Fatalf("duplicate-entry refusal had effects: writes=%d syncs=%d", duplicateDevice.writeCalls, duplicateDevice.syncCalls)
	}

	byteDevice := &memoryDevice{}
	tiny := limits()
	tiny.MaxRecordBytes = 1
	byteWriter, err := Open(byteDevice, 0, tiny)
	if err != nil {
		t.Fatal(err)
	}
	byteReceipt, err := byteWriter.Append(oneSequence(1))
	if err != storageleveldbversionedit.ErrRecordTooLarge || byteReceipt.Progress.Stage != storageleveldblogdurableappend.StageNoEffects || byteWriter.Poisoned() != nil {
		t.Fatalf("record-size refusal=(%+v,%v) poison=%v", byteReceipt, err, byteWriter.Poisoned())
	}
	if byteDevice.writeCalls != 0 || byteDevice.syncCalls != 0 {
		t.Fatalf("record-size refusal had effects: writes=%d syncs=%d", byteDevice.writeCalls, byteDevice.syncCalls)
	}

	overflowDevice := &memoryDevice{}
	overflowWriter, err := Open(overflowDevice, math.MaxInt64, limits())
	if err != nil {
		t.Fatal(err)
	}
	overflowReceipt, err := overflowWriter.Append(oneSequence(1))
	if err != storageleveldblogrecordplan.ErrExtentOverflow || overflowReceipt.Progress.Stage != storageleveldblogdurableappend.StageNoEffects || overflowWriter.Poisoned() != nil {
		t.Fatalf("extent refusal=(%+v,%v) poison=%v", overflowReceipt, err, overflowWriter.Poisoned())
	}
	if overflowDevice.writeCalls != 0 || overflowDevice.syncCalls != 0 || overflowWriter.End() != math.MaxInt64 {
		t.Fatalf("extent refusal changed state: writes=%d syncs=%d end=%d", overflowDevice.writeCalls, overflowDevice.syncCalls, overflowWriter.End())
	}
}

func TestPartialWritePoisonsAndNeverRetries(t *testing.T) {
	device := &memoryDevice{writeErr: errDevice, writeMode: "partial"}
	writer, err := Open(device, 0, limits())
	if err != nil {
		t.Fatal(err)
	}
	receipt, err := writer.Append(oneSequence(7))
	if err != errDevice || receipt.Progress.Stage != storageleveldblogdurableappend.StageWriteAttempted || !receipt.Poisoned || receipt.AcknowledgedEnd != 0 {
		t.Fatalf("partial append=(%+v,%v)", receipt, err)
	}
	poison := writer.Poisoned()
	if !errors.Is(poison, ErrWriterPoisoned) || !errors.Is(poison, errDevice) {
		t.Fatalf("poison=%v", poison)
	}
	var poisoned *PoisonedError
	if !errors.As(poison, &poisoned) || poisoned.Error() == "" {
		t.Fatalf("poison error formatting failed: %v", poison)
	}
	beforeWrites, beforeSyncs := device.writeCalls, device.syncCalls
	retry, retryErr := writer.Append(oneSequence(8))
	if !errors.Is(retryErr, ErrWriterPoisoned) || !errors.Is(retryErr, errDevice) || retry.Progress.Stage != storageleveldblogdurableappend.StageNoEffects || !retry.Poisoned {
		t.Fatalf("post-poison append=(%+v,%v)", retry, retryErr)
	}
	if device.writeCalls != beforeWrites || device.syncCalls != beforeSyncs || writer.End() != 0 {
		t.Fatalf("poisoned retry made effects: writes %d->%d syncs %d->%d end=%d", beforeWrites, device.writeCalls, beforeSyncs, device.syncCalls, writer.End())
	}
}

func TestLostSyncAcknowledgementPoisonsWithoutAdvancingEnd(t *testing.T) {
	device := &memoryDevice{syncErr: errDevice, syncAfter: true}
	writer, err := Open(device, 0, limits())
	if err != nil {
		t.Fatal(err)
	}
	receipt, err := writer.Append(oneSequence(9))
	if err != errDevice || receipt.Progress.Stage != storageleveldblogdurableappend.StageSyncUncertain || receipt.Progress.End == 0 || receipt.AcknowledgedEnd != 0 || !receipt.Poisoned {
		t.Fatalf("lost sync append=(%+v,%v)", receipt, err)
	}
	if writer.End() != 0 || len(device.durable) == 0 {
		t.Fatalf("acknowledged end=%d durable bytes=%d", writer.End(), len(device.durable))
	}
	before := device.writeCalls
	if _, err := writer.Append(oneSequence(10)); !errors.Is(err, errDevice) || device.writeCalls != before {
		t.Fatalf("post-sync-poison error=%v writes=%d before=%d", err, device.writeCalls, before)
	}
}

func TestConcurrentAppendsSerializeWriteAndSyncPairs(t *testing.T) {
	device := &memoryDevice{}
	writer, err := Open(device, 0, limits())
	if err != nil {
		t.Fatal(err)
	}
	const count = 24
	var workers sync.WaitGroup
	results := make(chan error, count)
	for sequence := uint64(1); sequence <= count; sequence++ {
		workers.Add(1)
		go func(sequence uint64) {
			defer workers.Done()
			_, err := writer.Append(oneSequence(sequence))
			results <- err
		}(sequence)
	}
	workers.Wait()
	close(results)
	for err := range results {
		if err != nil {
			t.Fatal(err)
		}
	}
	if len(device.writes) != count || device.syncCalls != count || len(device.syncSeqs) != count {
		t.Fatalf("writes=%d syncs=%d seqs=%d", len(device.writes), device.syncCalls, len(device.syncSeqs))
	}
	seen := make(map[uint64]bool, count)
	var priorEnd int64
	for index, call := range device.writes {
		if call.seq == 0 || seen[call.seq] {
			t.Fatalf("write[%d] seq=%d duplicate/order records=%+v", index, call.seq, device.writes)
		}
		seen[call.seq] = true
		if call.seq != device.syncSeqs[index] {
			t.Fatalf("write/sync interleaved at %d: write sequence=%d sync sequence=%d", index, call.seq, device.syncSeqs[index])
		}
		if call.offset < priorEnd {
			t.Fatalf("append offset regressed: %d < %d", call.offset, priorEnd)
		}
		priorEnd = call.offset + int64(len(call.bytes))
	}
	for sequence := uint64(1); sequence <= count; sequence++ {
		if !seen[sequence] {
			t.Fatalf("missing sequence %d", sequence)
		}
	}
	if writer.End() != priorEnd {
		t.Fatalf("End=%d physical end=%d", writer.End(), priorEnd)
	}
}

func TestZeroWriterIsInert(t *testing.T) {
	var writer Writer
	if receipt, err := writer.Append(oneSequence(1)); err != ErrUninitialized || !reflect.DeepEqual(receipt, Receipt{}) {
		t.Fatalf("zero Append=(%+v,%v)", receipt, err)
	}
	if writer.End() != 0 || writer.Poisoned() != nil {
		t.Fatalf("zero Writer end=%d poison=%v", writer.End(), writer.Poisoned())
	}
}

func FuzzAppendBoundedVersionEdits(f *testing.F) {
	f.Add([]byte("cmp"), uint64(17), uint8(0), uint8(0), uint8(64), uint8(8))
	f.Add([]byte("cross-block"), uint64(0), uint8(1), uint8(1), uint8(48), uint8(3))
	f.Add([]byte{}, uint64(math.MaxUint64), uint8(2), uint8(2), uint8(96), uint8(4))
	f.Add([]byte("over-budget"), uint64(23), uint8(1), uint8(2), uint8(0), uint8(0))
	f.Fuzz(func(t *testing.T, field []byte, sequence uint64, boundary, failure, maxRecord, entryBudget uint8) {
		if len(field) > 32 {
			field = field[:32]
		}
		limits := Limits{MaxRecordBytes: int(maxRecord % 97), MaxEntries: int(entryBudget % 5), MaxFieldBytes: 32}
		start := int64(0)
		switch boundary % 3 {
		case 1:
			start = int64(storageleveldblogfragment.BlockBytes - 8)
		case 2:
			start = int64(storageleveldblogfragment.BlockBytes - 4)
		}
		device := &memoryDevice{}
		switch failure % 3 {
		case 1:
			device.writeErr, device.writeMode = errDevice, "partial"
		case 2:
			device.syncErr, device.syncAfter = errDevice, true
		}
		writer, err := Open(device, start, limits)
		if err != nil {
			t.Fatal(err)
		}
		edit := storageleveldbversionedit.Edit{
			Comparator:   storageleveldbversionedit.OptionalBytes{Present: true, Value: bytes.Clone(field)},
			LogNumber:    storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
			LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: sequence},
		}
		receipt, appendErr := writer.Append(edit)
		if appendErr != nil && receipt.Progress.Stage == storageleveldblogdurableappend.StageNoEffects {
			if receipt.Poisoned || device.writeCalls != 0 || device.syncCalls != 0 || writer.End() != start || writer.Poisoned() != nil {
				t.Fatalf("preflight refusal had effects: receipt=%+v err=%v writes=%d syncs=%d end=%d", receipt, appendErr, device.writeCalls, device.syncCalls, writer.End())
			}
			return
		}
		wantStage := storageleveldblogdurableappend.StageWriteAttempted
		if appendErr == nil || failure%3 == 0 {
			if appendErr != nil {
				t.Fatalf("unfaulted valid append failed: %v", appendErr)
			}
			if failure%3 != 0 {
				t.Fatalf("injected write/sync failure unexpectedly succeeded at boundary %d", boundary%3)
			}
			if start == 0 {
				fragment, _, err := storageleveldblogfragment.Decode(0, device.working)
				if err != nil || fragment.Type != storageleveldblogfragment.Full {
					t.Fatalf("successful append frame=%+v err=%v", fragment, err)
				}
				decoded, err := storageleveldbversionedit.Decode(fragment.Payload, 3, 128)
				if err != nil || !decoded.Comparator.Present || !bytes.Equal(decoded.Comparator.Value, field) || !decoded.LogNumber.Present || decoded.LogNumber.Value != 3 || !decoded.LastSequence.Present || decoded.LastSequence.Value != sequence {
					t.Fatalf("decoded=%+v err=%v input field=%x sequence=%d", decoded, err, field, sequence)
				}
			}
			if receipt.Progress.Stage != storageleveldblogdurableappend.StageDurable || receipt.AcknowledgedEnd != writer.End() || receipt.Progress.End != writer.End() {
				t.Fatalf("durable receipt=%+v end=%d", receipt, writer.End())
			}
			return
		}
		if failure%3 == 2 {
			wantStage = storageleveldblogdurableappend.StageSyncUncertain
		}
		if appendErr != errDevice || receipt.Progress.Stage != wantStage || !receipt.Poisoned || receipt.AcknowledgedEnd != start || writer.End() != start {
			t.Fatalf("uncertain append=(%+v,%v) end=%d want stage=%d", receipt, appendErr, writer.End(), wantStage)
		}
		beforeWrites, beforeSyncs := device.writeCalls, device.syncCalls
		retry, retryErr := writer.Append(oneSequence(sequence + 1))
		if !errors.Is(retryErr, ErrWriterPoisoned) || !errors.Is(retryErr, errDevice) || retry.Progress.Stage != storageleveldblogdurableappend.StageNoEffects || !retry.Poisoned {
			t.Fatalf("poisoned retry=(%+v,%v)", retry, retryErr)
		}
		if device.writeCalls != beforeWrites || device.syncCalls != beforeSyncs || writer.End() != start {
			t.Fatalf("poisoned retry had effects or advanced end: writes %d->%d syncs %d->%d end=%d", beforeWrites, device.writeCalls, beforeSyncs, device.syncCalls, writer.End())
		}
	})
}

var _ SyncWriter = (*memoryDevice)(nil)
