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
	t.Helper()
	frame, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, payload)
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
