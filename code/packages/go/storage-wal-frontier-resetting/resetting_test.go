package storagewalfrontierresetting

import (
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointclear "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalfrontierprefix "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
)

type testDevice struct {
	geometry  blockdevicecontract.Geometry
	blocks    [][]byte
	events    []string
	writes    int
	flushes   int
	failWrite int
	failFlush int
	failRead  int64
	readErr   error
	writeErr  error
	flushErr  error
}

func newTestDevice() *testDevice {
	d := &testDevice{geometry: blockdevicecontract.Geometry{BlockCount: 80, BytesPerBlock: 64}, blocks: make([][]byte, 80), failRead: -1}
	for i := range d.blocks {
		d.blocks[i] = make([]byte, 64)
	}
	return d
}

func (d *testDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *testDevice) ReadBlock(block int64) ([]byte, error) {
	d.events = append(d.events, fmt.Sprintf("R%d", block))
	if block == d.failRead && d.readErr != nil {
		return nil, d.readErr
	}
	return append([]byte(nil), d.blocks[block]...), nil
}
func (d *testDevice) WriteBlock(block int64, bytes []byte) error {
	d.events = append(d.events, fmt.Sprintf("W%d", block))
	d.writes++
	if d.failWrite != 0 && d.writes == d.failWrite {
		return d.writeErr
	}
	copy(d.blocks[block], bytes)
	return nil
}
func (d *testDevice) Flush() error {
	d.events = append(d.events, "F")
	d.flushes++
	if d.failFlush != 0 && d.flushes == d.failFlush {
		return d.flushErr
	}
	return nil
}

func testLayouts(d *testDevice) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	geometry := d.geometry
	return storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 4, BlocksPerPage: 2},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 8, PageCount: 2, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 10, PageCount: 2, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 12, PageCount: 4, BlocksPerPage: 1}
}

func installCheckpoint(t *testing.T, d *testDevice, phase storagewalcheckpointrecord.Phase, epoch uint64) {
	t.Helper()
	frame, err := storagewalcheckpointrecord.Encode(storagewalcheckpointrecord.Record{Phase: phase, Epoch: epoch})
	if err != nil {
		t.Fatal(err)
	}
	for _, block := range []int{10, 11} {
		copy(d.blocks[block], frame)
	}
	for block := 12; block < 16; block++ {
		for i := range d.blocks[block] {
			d.blocks[block][i] = 0x7b
		}
	}
}

func TestPrepareWritesZeroRankToFourSlotsAfterWholeClearLog(t *testing.T) {
	d := newTestDevice()
	installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 7)
	log, data, checkpoint, frontier := testLayouts(d)
	dataBefore := cloneBlocks(d.blocks[8:10])
	checkpointBefore := cloneBlocks(d.blocks[10:12])

	got, err := Prepare(d, log, data, checkpoint, frontier, 7)
	if err != nil {
		t.Fatal(err)
	}
	if !got.Prepared || !got.Attempted || got.LastSlot != 3 || got.WrittenBlocks != 1 || got.ConfirmedCopies != 4 {
		t.Fatalf("unexpected completed report: %+v", got)
	}
	if got.Checkpoint.Record != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 7}) {
		t.Fatalf("wrong selected checkpoint: %+v", got.Checkpoint)
	}
	frame, err := storagewalfrontierrecord.Encode(storagewalfrontierrecord.Record{Epoch: 7, Generation: 1})
	if err != nil {
		t.Fatal(err)
	}
	for slot := 0; slot < 4; slot++ {
		want := make([]byte, 64)
		copy(want, frame)
		if !reflect.DeepEqual(d.blocks[12+slot], want) {
			t.Fatalf("slot %d mismatch: got %x want %x", slot, d.blocks[12+slot], want)
		}
	}
	if !reflect.DeepEqual(cloneBlocks(d.blocks[8:10]), dataBefore) || !reflect.DeepEqual(cloneBlocks(d.blocks[10:12]), checkpointBefore) {
		t.Fatal("preparation changed data or selected checkpoint bytes")
	}
	firstWrite := -1
	for index, event := range d.events {
		if event[0] == 'W' || event == "F" {
			firstWrite = index
			break
		}
	}
	if firstWrite != 10 {
		t.Fatalf("expected all checkpoint and log reads before effects, first effect=%d events=%v", firstWrite, d.events)
	}
}

func TestPrepareRefusalsHaveNoEffectsAndIdentifyFirstDirtyOrUnreadableLogPage(t *testing.T) {
	tests := []struct {
		name  string
		setup func(*testing.T, *testDevice)
		cause error
		page  int64
		epoch uint64
	}{
		{name: "zero epoch", setup: func(*testing.T, *testDevice) {}, cause: storagewalreadycommit.ErrInvalidEpoch, page: -1, epoch: 0},
		{name: "epoch over portable bound", setup: func(*testing.T, *testDevice) {}, cause: storagewalreadycommit.ErrInvalidEpoch, page: -1, epoch: maxPortableEpoch + 1},
		{name: "ready phase", setup: func(t *testing.T, d *testDevice) { installCheckpoint(t, d, storagewalcheckpointrecord.Ready, 7) }, cause: storagewalcheckpointclear.ErrCheckpointNotResetting, page: -1, epoch: 7},
		{name: "wrong epoch", setup: func(t *testing.T, d *testDevice) { installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 8) }, cause: storagewalreadycommit.ErrCheckpointEpoch, page: -1, epoch: 7},
		{name: "dirty page", setup: func(t *testing.T, d *testDevice) {
			installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 7)
			d.blocks[4][63] = 1
		}, cause: ErrLogNotCleared, page: 2, epoch: 7},
		{name: "read page", setup: func(t *testing.T, d *testDevice) {
			installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 7)
			d.failRead = 4
			d.readErr = errors.New("read stopped")
		}, cause: nil, page: 2, epoch: 7},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			d := newTestDevice()
			test.setup(t, d)
			log, data, checkpoint, frontier := testLayouts(d)
			before := cloneBlocks(d.blocks)
			got, err := Prepare(d, log, data, checkpoint, frontier, test.epoch)
			if err == nil || !reflect.DeepEqual(got, Report{}) || d.writes != 0 || d.flushes != 0 || !reflect.DeepEqual(d.blocks, before) {
				t.Fatalf("refusal had effects: report=%+v err=%v writes=%d flushes=%d", got, err, d.writes, d.flushes)
			}
			if test.page >= 0 {
				var slotErr storagewalfrontierprefix.SlotError
				if !errors.As(err, &slotErr) || slotErr.Page != test.page {
					t.Fatalf("wrong slot error: %#v", err)
				}
				if test.cause != nil && !errors.Is(err, test.cause) {
					t.Fatalf("wrong cause: got %v want %v", err, test.cause)
				}
				if test.cause == nil && slotErr.Cause != d.readErr {
					t.Fatalf("read error cause not forwarded: got %v want %v", slotErr.Cause, d.readErr)
				}
			} else if err != test.cause {
				t.Fatalf("wrong error identity: got %v want %v", err, test.cause)
			}
		})
	}
}

func TestPrepareLayoutAndDeviceGeometryPrecedeAnyReadsOrWrites(t *testing.T) {
	d := newTestDevice()
	installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 7)
	log, data, checkpoint, frontier := testLayouts(d)
	frontier.FirstBlock = log.FirstBlock
	before := cloneBlocks(d.blocks)
	got, err := Prepare(d, log, data, checkpoint, frontier, 7)
	if err == nil || !reflect.DeepEqual(got, Report{}) || len(d.events) != 0 || !reflect.DeepEqual(d.blocks, before) {
		t.Fatalf("invalid layout did not refuse before reads: report=%+v err=%v events=%v", got, err, d.events)
	}

	d = newTestDevice()
	installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 7)
	log, data, checkpoint, frontier = testLayouts(d)
	d.geometry.BytesPerBlock = 32
	before = cloneBlocks(d.blocks)
	got, err = Prepare(d, log, data, checkpoint, frontier, 7)
	if !errors.Is(err, storagepageio.ErrGeometryMismatch) || !reflect.DeepEqual(got, Report{}) || d.writes != 0 || d.flushes != 0 || !reflect.DeepEqual(d.blocks, before) {
		t.Fatalf("device geometry mismatch did not refuse cleanly: report=%+v err=%v", got, err)
	}
}

func TestPrepareReportsEachInterruptedSlotPrefix(t *testing.T) {
	for slot := 0; slot < 4; slot++ {
		t.Run(fmt.Sprint(slot), func(t *testing.T) {
			d := newTestDevice()
			installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 7)
			d.failFlush = slot + 1
			d.flushErr = errors.New("barrier stopped")
			log, data, checkpoint, frontier := testLayouts(d)
			got, err := Prepare(d, log, data, checkpoint, frontier, 7)
			if err != d.flushErr || got.Prepared || !got.Attempted || got.LastSlot != int64(slot) || got.WrittenBlocks != 1 || got.ConfirmedCopies != slot {
				t.Fatalf("wrong interrupted receipt: report=%+v err=%v", got, err)
			}
		})
	}
	for slot := 0; slot < 4; slot++ {
		t.Run(fmt.Sprintf("write-%d", slot), func(t *testing.T) {
			d := newTestDevice()
			installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 7)
			d.failWrite = slot + 1
			d.writeErr = errors.New("write stopped")
			log, data, checkpoint, frontier := testLayouts(d)
			got, err := Prepare(d, log, data, checkpoint, frontier, 7)
			if err != d.writeErr || got.Prepared || !got.Attempted || got.LastSlot != int64(slot) || got.WrittenBlocks != 0 || got.ConfirmedCopies != slot {
				t.Fatalf("wrong interrupted receipt: report=%+v err=%v", got, err)
			}
		})
	}
}

func TestPrepareRetryRewritesSameFourCopies(t *testing.T) {
	d := newTestDevice()
	installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 19)
	log, data, checkpoint, frontier := testLayouts(d)
	first, err := Prepare(d, log, data, checkpoint, frontier, 19)
	if err != nil {
		t.Fatal(err)
	}
	want := cloneBlocks(d.blocks[12:16])
	second, err := Prepare(d, log, data, checkpoint, frontier, 19)
	if err != nil || !second.Prepared || second.ConfirmedCopies != 4 || !reflect.DeepEqual(d.blocks[12:16], want) {
		t.Fatalf("retry differs: first=%+v second=%+v err=%v", first, second, err)
	}
}

func cloneBlocks(blocks [][]byte) [][]byte {
	copyOf := make([][]byte, len(blocks))
	for i, block := range blocks {
		copyOf[i] = append([]byte(nil), block...)
	}
	return copyOf
}

func FuzzPrepareStageReceiptInvariant(f *testing.F) {
	f.Add(uint8(0), uint8(0))
	f.Add(uint8(2), uint8(1))
	f.Add(uint8(4), uint8(4))
	f.Fuzz(func(t *testing.T, dirtyPage, failAt uint8) {
		d := newTestDevice()
		installCheckpoint(t, d, storagewalcheckpointrecord.Resetting, 7)
		if dirtyPage < 4 && dirtyPage%2 == 0 {
			d.blocks[int(dirtyPage)*2][0] = 1
		}
		if failAt > 0 && failAt <= 4 {
			d.failFlush = int(failAt)
			d.flushErr = errors.New("fuzz barrier")
		}
		log, data, checkpoint, frontier := testLayouts(d)
		got, err := Prepare(d, log, data, checkpoint, frontier, 7)
		if err == nil {
			if !got.Prepared || got.ConfirmedCopies != 4 || got.LastSlot != 3 {
				t.Fatalf("success receipt inconsistent: %+v", got)
			}
		} else {
			if got.Prepared || got.ConfirmedCopies < 0 || got.ConfirmedCopies > 3 {
				t.Fatalf("failure receipt inconsistent: %+v; %v", got, err)
			}
		}
	})
}
