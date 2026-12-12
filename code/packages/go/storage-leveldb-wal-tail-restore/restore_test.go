package storageleveldbwaltailrestore

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"reflect"
	"testing"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
)

var errInjected = errors.New("injected device failure")

type memoryDevice struct {
	working       []byte
	durable       []byte
	events        []string
	readErr       error
	truncateErr   error
	truncateAfter bool
	syncErr       error
	syncAfter     bool
}

func (device *memoryDevice) ReadAt(dst []byte, offset int64) (int, error) {
	device.events = append(device.events, "read")
	if device.readErr != nil {
		return 0, device.readErr
	}
	if offset < 0 {
		return 0, errors.New("negative offset")
	}
	if offset >= int64(len(device.working)) {
		return 0, io.EOF
	}
	n := copy(dst, device.working[offset:])
	if n < len(dst) {
		return n, io.EOF
	}
	return n, nil
}

func (device *memoryDevice) Truncate(size int64) error {
	device.events = append(device.events, "truncate")
	if device.truncateErr != nil && !device.truncateAfter {
		return device.truncateErr
	}
	if size < 0 || size > int64(len(device.working)) {
		return errors.New("invalid truncate size")
	}
	device.working = append([]byte(nil), device.working[:size]...)
	if device.truncateErr != nil {
		return device.truncateErr
	}
	return nil
}

func (device *memoryDevice) Sync() error {
	device.events = append(device.events, "sync")
	if device.syncErr != nil && !device.syncAfter {
		return device.syncErr
	}
	device.durable = append([]byte(nil), device.working...)
	return device.syncErr
}

func (device *memoryDevice) crash() { device.working = append([]byte(nil), device.durable...) }

func emptyBatch(sequence uint64) []byte {
	batch := make([]byte, 12)
	binary.LittleEndian.PutUint64(batch[:8], sequence)
	return batch
}

func putBatch(sequence uint64) []byte {
	batch := emptyBatch(sequence)
	binary.LittleEndian.PutUint32(batch[8:12], 1)
	return append(batch, 1, 1, 'k', 1, 'v')
}

func putBatchValue(sequence uint64, value byte) []byte {
	batch := emptyBatch(sequence)
	binary.LittleEndian.PutUint32(batch[8:12], 1)
	return append(batch, 1, 1, 'k', 1, value)
}

func batchWithLargeValue(sequence uint64, valueLength int) []byte {
	batch := emptyBatch(sequence)
	binary.LittleEndian.PutUint32(batch[8:12], 1)
	batch = append(batch, 1, 1, 'k')
	length := uint64(valueLength)
	for length >= 0x80 {
		batch = append(batch, byte(length)|0x80)
		length >>= 7
	}
	batch = append(batch, byte(length))
	return append(batch, bytes.Repeat([]byte{'v'}, valueLength)...)
}

func fullFrame(t *testing.T, payload []byte) []byte {
	return fullFrameAt(t, 0, payload)
}

func fullFrameAt(t *testing.T, offset int64, payload []byte) []byte {
	t.Helper()
	frame, err := storageleveldblogfragment.Encode(offset, storageleveldblogfragment.Full, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func fragmentedTornTail(t *testing.T, start int64, blocks int, finalPayload []byte) []byte {
	t.Helper()
	var tail []byte
	position := start
	for block := 0; block < blocks; block++ {
		withinBlock := position % storageleveldblogfragment.BlockBytes
		remaining := storageleveldblogfragment.BlockBytes - withinBlock
		payload := bytes.Repeat([]byte{'f'}, int(remaining)-storageleveldblogfragment.HeaderBytes)
		kind := storageleveldblogfragment.First
		if block > 0 {
			kind = storageleveldblogfragment.Middle
		}
		frame, err := storageleveldblogfragment.Encode(withinBlock, kind, payload)
		if err != nil {
			t.Fatal(err)
		}
		tail = append(tail, frame...)
		position += int64(len(frame))
	}
	last, err := storageleveldblogfragment.Encode(position%storageleveldblogfragment.BlockBytes, storageleveldblogfragment.Last, finalPayload)
	if err != nil {
		t.Fatal(err)
	}
	return append(tail, last[:len(last)-2]...)
}

func limits() storageleveldbwalfilerecovery.Limits {
	return storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 1 << 20, MaxOperations: 32, MaxFieldBytes: 1 << 20}
}

func TestRestoreShrinksTornMultiBlockTailThenSyncs(t *testing.T) {
	accepted := fullFrame(t, putBatch(7))
	tail := fragmentedTornTail(t, int64(len(accepted)), 2, []byte("unfinished"))
	image := append(append([]byte(nil), accepted...), tail...)
	device := &memoryDevice{working: image, durable: append([]byte(nil), image...)}
	got, receipt, err := Restore(device, int64(len(image)), limits())
	if err != nil {
		t.Fatal(err)
	}
	if receipt != (Receipt{Stage: StageReady, AppendOffset: int64(len(accepted)), Truncated: true}) {
		t.Fatalf("receipt=%+v", receipt)
	}
	if !got.HasSequence || got.LastSequence != 7 || !bytes.Equal(device.working, accepted) || !bytes.Equal(device.durable, accepted) {
		t.Fatalf("result=%+v working=%d durable=%d", got, len(device.working), len(device.durable))
	}
	if !reflect.DeepEqual(device.events[len(device.events)-2:], []string{"truncate", "sync"}) {
		t.Fatalf("tail effects=%v", device.events)
	}
}

func TestRestoreCleanAndEmptyStillSyncExactlyOnce(t *testing.T) {
	for name, image := range map[string][]byte{
		"clean": fullFrame(t, emptyBatch(0)),
		"empty": nil,
	} {
		t.Run(name, func(t *testing.T) {
			device := &memoryDevice{working: append([]byte(nil), image...), durable: append([]byte(nil), image...)}
			_, receipt, err := Restore(device, int64(len(image)), limits())
			if err != nil {
				t.Fatal(err)
			}
			if receipt != (Receipt{Stage: StageReady, AppendOffset: int64(len(image)), Truncated: false}) {
				t.Fatalf("receipt=%+v", receipt)
			}
			if len(device.events) == 0 || device.events[len(device.events)-1] != "sync" {
				t.Fatalf("last effect is not one sync: %v", device.events)
			}
			if count(device.events, "truncate") != 0 || count(device.events, "sync") != 1 {
				t.Fatalf("effects=%v", device.events)
			}
		})
	}
}

func TestRestoreCountsEmptyBatchAndTrimsLegitimateShortBlockTrailer(t *testing.T) {
	// This payload makes the complete frame end four bytes before the physical
	// block boundary. LevelDB treats those final four bytes as a short trailer.
	batch := batchWithLargeValue(99, 32_739)
	frame := fullFrame(t, batch)
	if len(frame) != storageleveldblogfragment.BlockBytes-4 {
		t.Fatalf("fixture frame size=%d", len(frame))
	}
	image := append(append([]byte(nil), frame...), 0, 0, 0, 0)
	device := &memoryDevice{working: image, durable: append([]byte(nil), image...)}
	got, receipt, err := Restore(device, int64(len(image)), limits())
	if err != nil {
		t.Fatal(err)
	}
	if receipt != (Receipt{Stage: StageReady, AppendOffset: int64(len(frame)), Truncated: true}) {
		t.Fatalf("receipt=%+v", receipt)
	}
	if !got.HasSequence || got.LastSequence != 99 || got.Run.Len() != 1 || len(device.working) != len(frame) {
		t.Fatalf("result=%+v working=%d", got, len(device.working))
	}

	empty := fullFrame(t, emptyBatch(100))
	tail := append(append([]byte(nil), empty...), fragmentedTornTail(t, int64(len(empty)), 0, []byte("x"))...)
	device = &memoryDevice{working: tail, durable: append([]byte(nil), tail...)}
	got, receipt, err = Restore(device, int64(len(tail)), limits())
	if err != nil || receipt != (Receipt{Stage: StageReady, AppendOffset: int64(len(empty)), Truncated: true}) {
		t.Fatalf("empty-batch restore=(%+v,%+v,%v)", got, receipt, err)
	}
	if got.HasSequence || got.Run.Len() != 0 {
		t.Fatalf("empty batch advanced logical sequence: %+v", got)
	}
}

func TestRestorePreflightFailureHasNoMutationAndPreservesError(t *testing.T) {
	image := fullFrame(t, emptyBatch(1))
	device := &memoryDevice{working: image, durable: append([]byte(nil), image...), readErr: errInjected}
	got, receipt, err := Restore(device, int64(len(image)), limits())
	if got.HasSequence || receipt != (Receipt{Stage: StageNoEffects}) || err != errInjected {
		t.Fatalf("result=%+v receipt=%+v err=%v", got, receipt, err)
	}
	if count(device.events, "truncate") != 0 || count(device.events, "sync") != 0 {
		t.Fatalf("preflight caused mutation: %v", device.events)
	}
}

func TestTruncateFailureIsUnknownAndRetrySyncsCurrentSize(t *testing.T) {
	accepted := fullFrame(t, emptyBatch(3))
	image := append(append([]byte(nil), accepted...), []byte("torn")...)
	device := &memoryDevice{working: image, durable: append([]byte(nil), image...), truncateErr: errInjected, truncateAfter: true}
	got, first, err := Restore(device, int64(len(image)), limits())
	if got.HasSequence || err != errInjected || first != (Receipt{Stage: StageTruncateAttempted, AppendOffset: int64(len(accepted)), Truncated: false}) {
		t.Fatalf("first result=%+v receipt=%+v err=%v", got, first, err)
	}
	if len(device.working) != len(accepted) || len(device.durable) != len(image) {
		t.Fatalf("effect model working=%d durable=%d", len(device.working), len(device.durable))
	}
	device.truncateErr = nil
	device.truncateAfter = false
	_, retry, err := Restore(device, int64(len(device.working)), limits())
	if err != nil || retry != (Receipt{Stage: StageReady, AppendOffset: int64(len(accepted)), Truncated: false}) {
		t.Fatalf("retry receipt=%+v err=%v", retry, err)
	}
	if count(device.events, "truncate") != 1 || count(device.events, "sync") != 1 {
		t.Fatalf("retry effects=%v", device.events)
	}
}

func TestTruncateRefusalBeforeEffectDoesNotSync(t *testing.T) {
	accepted := fullFrame(t, emptyBatch(3))
	image := append(append([]byte(nil), accepted...), fragmentedTornTail(t, int64(len(accepted)), 0, []byte("tail"))...)
	device := &memoryDevice{working: image, durable: append([]byte(nil), image...), truncateErr: errInjected}
	_, receipt, err := Restore(device, int64(len(image)), limits())
	if err != errInjected || receipt != (Receipt{Stage: StageTruncateAttempted, AppendOffset: int64(len(accepted)), Truncated: false}) {
		t.Fatalf("receipt=%+v err=%v", receipt, err)
	}
	if len(device.working) != len(image) || count(device.events, "sync") != 0 {
		t.Fatalf("truncate refusal changed view/effects: len=%d events=%v", len(device.working), device.events)
	}
}

func TestSyncFailurePreservesTruncateReceiptAndRetrySyncs(t *testing.T) {
	accepted := fullFrame(t, emptyBatch(4))
	image := append(append([]byte(nil), accepted...), fragmentedTornTail(t, int64(len(accepted)), 0, []byte("tail"))...)
	device := &memoryDevice{working: image, durable: append([]byte(nil), image...), syncErr: errInjected}
	_, first, err := Restore(device, int64(len(image)), limits())
	if err != errInjected || first != (Receipt{Stage: StageSyncUncertain, AppendOffset: int64(len(accepted)), Truncated: true}) {
		t.Fatalf("first receipt=%+v err=%v", first, err)
	}
	if len(device.working) != len(accepted) || len(device.durable) != len(image) {
		t.Fatalf("working=%d durable=%d", len(device.working), len(device.durable))
	}
	device.syncErr = nil
	_, retry, err := Restore(device, int64(len(device.working)), limits())
	if err != nil || retry != (Receipt{Stage: StageReady, AppendOffset: int64(len(accepted)), Truncated: false}) {
		t.Fatalf("retry receipt=%+v err=%v", retry, err)
	}
	if count(device.events, "truncate") != 1 || count(device.events, "sync") != 2 {
		t.Fatalf("retry effects=%v", device.events)
	}
}

func TestLostSyncAcknowledgementStillRequiresRetrySync(t *testing.T) {
	accepted := fullFrame(t, emptyBatch(5))
	image := append(append([]byte(nil), accepted...), fragmentedTornTail(t, int64(len(accepted)), 0, []byte("x"))...)
	device := &memoryDevice{working: image, durable: append([]byte(nil), image...), syncErr: errInjected, syncAfter: true}
	_, first, err := Restore(device, int64(len(image)), limits())
	if err != errInjected || first != (Receipt{Stage: StageSyncUncertain, AppendOffset: int64(len(accepted)), Truncated: true}) {
		t.Fatalf("first receipt=%+v err=%v", first, err)
	}
	device.crash()
	device.syncErr = nil
	_, retry, err := Restore(device, int64(len(device.working)), limits())
	if err != nil || retry != (Receipt{Stage: StageReady, AppendOffset: int64(len(accepted)), Truncated: false}) {
		t.Fatalf("retry receipt=%+v err=%v", retry, err)
	}
	if count(device.events, "sync") != 2 {
		t.Fatalf("retry skipped durability barrier: %v", device.events)
	}
}

func TestRestoreWithBudgetExactCapsCleanAndTorn(t *testing.T) {
	budget := Budget{MaxOperationsPerFile: 1, MaxRetainedEntries: 1}
	accepted := fullFrame(t, putBatch(7))
	for name, image := range map[string][]byte{
		"clean": accepted,
		"torn":  append(append([]byte(nil), accepted...), fragmentedTornTail(t, int64(len(accepted)), 0, []byte("unfinished"))...),
	} {
		t.Run(name, func(t *testing.T) {
			device := &memoryDevice{working: append([]byte(nil), image...), durable: append([]byte(nil), image...)}
			got, receipt, err := RestoreWithBudget(device, int64(len(image)), limits(), budget)
			if err != nil || got.Run.Len() != 1 || !got.HasSequence || got.LastSequence != 7 {
				t.Fatalf("bounded restore=(%+v,%+v,%v)", got, receipt, err)
			}
			wantOffset := int64(len(accepted))
			wantTruncated := name == "torn"
			if !wantTruncated {
				wantOffset = int64(len(image))
			}
			if receipt != (Receipt{Stage: StageReady, AppendOffset: wantOffset, Truncated: wantTruncated}) {
				t.Fatalf("receipt=%+v", receipt)
			}
			if count(device.events, "truncate") != btoi(wantTruncated) || count(device.events, "sync") != 1 {
				t.Fatalf("effects=%v", device.events)
			}
		})
	}
}

func TestRestoreWithBudgetZeroAdmitsEmptyInputs(t *testing.T) {
	budget := Budget{}
	for name, image := range map[string][]byte{
		"empty file":  nil,
		"empty batch": fullFrame(t, emptyBatch(0)),
	} {
		t.Run(name, func(t *testing.T) {
			device := &memoryDevice{working: append([]byte(nil), image...), durable: append([]byte(nil), image...)}
			got, receipt, err := RestoreWithBudget(device, int64(len(image)), limits(), budget)
			if err != nil || got.Run.Len() != 0 || got.HasSequence || receipt != (Receipt{Stage: StageReady, AppendOffset: int64(len(image))}) {
				t.Fatalf("zero-budget restore=(%+v,%+v,%v)", got, receipt, err)
			}
			if count(device.events, "truncate") != 0 || count(device.events, "sync") != 1 {
				t.Fatalf("zero-budget effects=%v", device.events)
			}
		})
	}
}

func TestRestoreWithBudgetRefusalsHaveNoMutationEffects(t *testing.T) {
	image := fullFrame(t, putBatch(3))
	for name, test := range map[string]struct {
		budget Budget
		want   error
	}{
		"operation count":  {budget: Budget{MaxOperationsPerFile: 0, MaxRetainedEntries: 1}, want: storageleveldbwalfilerecovery.ErrEntryLimit},
		"retained entries": {budget: Budget{MaxOperationsPerFile: 1, MaxRetainedEntries: 0}, want: ErrRetainedEntryLimit},
	} {
		t.Run(name, func(t *testing.T) {
			device := &memoryDevice{working: append([]byte(nil), image...), durable: append([]byte(nil), image...)}
			got, receipt, err := RestoreWithBudget(device, int64(len(image)), limits(), test.budget)
			if err != test.want || !reflect.DeepEqual(got, storageleveldbwalfilerecovery.Recovered{}) || receipt != (Receipt{Stage: StageNoEffects}) {
				t.Fatalf("refusal=(%+v,%+v,%v), want %v", got, receipt, err, test.want)
			}
			if count(device.events, "truncate") != 0 || count(device.events, "sync") != 0 {
				t.Fatalf("budget refusal mutated device: %v", device.events)
			}
		})
	}
}

func TestRestoreWithBudgetChargesOperationsButChecksExactRetainedRun(t *testing.T) {
	first := fullFrame(t, putBatchValue(9, 'a'))
	second := fullFrameAt(t, int64(len(first)), putBatchValue(9, 'b'))
	image := append(append([]byte(nil), first...), second...)
	device := &memoryDevice{working: append([]byte(nil), image...), durable: append([]byte(nil), image...)}
	got, receipt, err := RestoreWithBudget(device, int64(len(image)), limits(), Budget{MaxOperationsPerFile: 2, MaxRetainedEntries: 1})
	if err != nil || receipt != (Receipt{Stage: StageReady, AppendOffset: int64(len(image))}) || got.Run.Len() != 1 {
		t.Fatalf("repeated identical internal key=(%+v,%+v,%v)", got, receipt, err)
	}
	entry, ok := got.Run.EntryAt(0)
	if !ok || string(entry.Value) != "b" {
		t.Fatalf("detached retained entry=%+v ok=%t", entry, ok)
	}

	operationLimited := &memoryDevice{working: append([]byte(nil), image...), durable: append([]byte(nil), image...)}
	got, receipt, err = RestoreWithBudget(operationLimited, int64(len(image)), limits(), Budget{MaxOperationsPerFile: 1, MaxRetainedEntries: 1})
	if err != storageleveldbwalfilerecovery.ErrEntryLimit || !reflect.DeepEqual(got, storageleveldbwalfilerecovery.Recovered{}) || receipt != (Receipt{Stage: StageNoEffects}) {
		t.Fatalf("conservative operation refusal=(%+v,%+v,%v)", got, receipt, err)
	}
	if count(operationLimited.events, "truncate") != 0 || count(operationLimited.events, "sync") != 0 {
		t.Fatalf("operation refusal mutated: %v", operationLimited.events)
	}

	entryLimited := &memoryDevice{working: append([]byte(nil), image...), durable: append([]byte(nil), image...)}
	got, receipt, err = RestoreWithBudget(entryLimited, int64(len(image)), limits(), Budget{MaxOperationsPerFile: 2, MaxRetainedEntries: 0})
	if err != ErrRetainedEntryLimit || !reflect.DeepEqual(got, storageleveldbwalfilerecovery.Recovered{}) || receipt != (Receipt{Stage: StageNoEffects}) {
		t.Fatalf("exact retained refusal=(%+v,%+v,%v)", got, receipt, err)
	}
	if count(entryLimited.events, "truncate") != 0 || count(entryLimited.events, "sync") != 0 {
		t.Fatalf("entry refusal mutated: %v", entryLimited.events)
	}
}

func TestRestoreWithBudgetPreservesReadAndSemanticErrorOrder(t *testing.T) {
	image := fullFrame(t, emptyBatch(0))
	device := &memoryDevice{working: image, durable: append([]byte(nil), image...), readErr: errInjected}
	got, receipt, err := RestoreWithBudget(device, int64(len(image)), limits(), Budget{})
	if got.HasSequence || err != errInjected || receipt != (Receipt{Stage: StageNoEffects}) {
		t.Fatalf("raw read refusal=(%+v,%+v,%v)", got, receipt, err)
	}
	if count(device.events, "truncate") != 0 || count(device.events, "sync") != 0 {
		t.Fatalf("read refusal mutated: %v", device.events)
	}

	malformed := make([]byte, 12)
	binary.LittleEndian.PutUint32(malformed[8:], 1)
	malformedImage := fullFrame(t, malformed)
	legacyErr := error(nil)
	_, _, legacyErr = storageleveldbwalfilerecovery.RecoverForAppend(bytes.NewReader(malformedImage), int64(len(malformedImage)), limits())
	if legacyErr == nil {
		t.Fatal("malformed WriteBatch fixture was accepted")
	}
	device = &memoryDevice{working: malformedImage, durable: append([]byte(nil), malformedImage...)}
	got, receipt, err = RestoreWithBudget(device, int64(len(malformedImage)), limits(), Budget{MaxOperationsPerFile: 0})
	if err != legacyErr || !reflect.DeepEqual(got, storageleveldbwalfilerecovery.Recovered{}) || receipt != (Receipt{Stage: StageNoEffects}) {
		t.Fatalf("malformed batch must precede cap=(%+v,%+v,%v), legacy=%v", got, receipt, err, legacyErr)
	}
	if count(device.events, "truncate") != 0 || count(device.events, "sync") != 0 {
		t.Fatalf("semantic refusal mutated: %v", device.events)
	}
}

func FuzzRestoreWithBudget(f *testing.F) {
	f.Add(uint8(0), uint8(0), false)
	f.Add(uint8(1), uint8(1), false)
	f.Add(uint8(5), uint8(4), true)
	f.Add(uint8(7), uint8(7), false)
	f.Fuzz(func(t *testing.T, rawOperations, rawBudget uint8, torn bool) {
		operationsCount := int(rawOperations % 8)
		budgetCount := uint64(rawBudget % 9)
		batch := emptyBatch(12)
		binary.LittleEndian.PutUint32(batch[8:], uint32(operationsCount))
		for index := range operationsCount {
			batch = append(batch, 1, 1, byte('a'+index%4), 1, byte('A'+index%4))
		}
		accepted := fullFrame(t, batch)
		image := append([]byte(nil), accepted...)
		if torn {
			image = append(image, fragmentedTornTail(t, int64(len(image)), 0, []byte("unfinished"))...)
		}
		device := &memoryDevice{working: append([]byte(nil), image...), durable: append([]byte(nil), image...)}
		got, receipt, err := RestoreWithBudget(device, int64(len(image)), limits(), Budget{MaxOperationsPerFile: budgetCount, MaxRetainedEntries: uint64(operationsCount)})
		if uint64(operationsCount) > budgetCount {
			if err != storageleveldbwalfilerecovery.ErrEntryLimit || !reflect.DeepEqual(got, storageleveldbwalfilerecovery.Recovered{}) || receipt != (Receipt{Stage: StageNoEffects}) {
				t.Fatalf("over operation cap=(%+v,%+v,%v)", got, receipt, err)
			}
			if count(device.events, "truncate") != 0 || count(device.events, "sync") != 0 {
				t.Fatalf("over-cap effects=%v", device.events)
			}
			return
		}
		if err != nil || got.Run.Len() != operationsCount || count(device.events, "sync") != 1 || count(device.events, "truncate") != btoi(torn) {
			t.Fatalf("within-cap=(%+v,%+v,%v) effects=%v", got, receipt, err, device.events)
		}
	})
}

func btoi(value bool) int {
	if value {
		return 1
	}
	return 0
}

func count(events []string, value string) int {
	n := 0
	for _, event := range events {
		if event == value {
			n++
		}
	}
	return n
}

func FuzzRestoreNeverGrowsAndReturnsOnlyAdmittedPrefix(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte("torn"))
	f.Add([]byte{0, 0, 0, 0, 1, 0, 1})
	f.Fuzz(func(t *testing.T, suffix []byte) {
		if len(suffix) > 512 {
			t.Skip()
		}
		accepted := fullFrame(t, emptyBatch(9))
		image := append(append([]byte(nil), accepted...), suffix...)
		device := &memoryDevice{working: image, durable: append([]byte(nil), image...)}
		_, receipt, err := Restore(device, int64(len(image)), limits())
		if err == nil {
			if receipt.Stage != StageReady || receipt.AppendOffset > int64(len(image)) || int64(len(device.working)) != receipt.AppendOffset {
				t.Fatalf("invalid successful receipt=%+v size=%d", receipt, len(device.working))
			}
			if !bytes.Equal(device.durable, device.working) {
				t.Fatal("successful restore did not sync its final view")
			}
		} else if receipt.Stage == StageNoEffects {
			if count(device.events, "truncate") != 0 || count(device.events, "sync") != 0 {
				t.Fatalf("preflight refusal had effects: %v", device.events)
			}
		}
	})
}
