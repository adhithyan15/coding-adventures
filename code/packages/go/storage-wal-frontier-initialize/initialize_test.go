package storagewalfrontierinitialize

import (
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalfrontierresetting "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-resetting"
)

type testDevice struct {
	geometry       blockdevicecontract.Geometry
	blocks         [][]byte
	reads          []int64
	writes         []int64
	flushes        int
	failWrite      int
	failFlush      int
	readErrorBlock int64
	badWidthBlock  int64
	readError      error
	writeError     error
	flushError     error
}

func newTestDevice() *testDevice {
	d := &testDevice{geometry: blockdevicecontract.Geometry{BlockCount: 80, BytesPerBlock: 64}, blocks: make([][]byte, 80), readErrorBlock: -1, badWidthBlock: -1}
	for i := range d.blocks {
		d.blocks[i] = make([]byte, 64)
	}
	return d
}
func (d *testDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *testDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if block == d.readErrorBlock && d.readError != nil {
		return nil, d.readError
	}
	if block == d.badWidthBlock {
		return []byte{0}, nil
	}
	return append([]byte(nil), d.blocks[block]...), nil
}
func (d *testDevice) WriteBlock(block int64, bytes []byte) error {
	d.writes = append(d.writes, block)
	if d.failWrite > 0 && len(d.writes) == d.failWrite {
		return d.writeError
	}
	copy(d.blocks[block], bytes)
	return nil
}
func (d *testDevice) Flush() error {
	d.flushes++
	if d.failFlush > 0 && d.flushes == d.failFlush {
		return d.flushError
	}
	return nil
}

func testLayouts(d *testDevice) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	g := d.geometry
	return storagepagelayout.Layout{Geometry: g, FirstBlock: 0, PageCount: 3, BlocksPerPage: 2},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 6, PageCount: 1, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 7, PageCount: 2, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 9, PageCount: 4, BlocksPerPage: 1}
}

func setCheckpoint(t *testing.T, d *testDevice, slot int, record storagewalcheckpointrecord.Record, staged bool) {
	t.Helper()
	frame, err := storagewalcheckpointslot.Stage(record)
	if err != nil {
		t.Fatal(err)
	}
	if !staged {
		frame[storagewalcheckpointslot.GuardOffset] = 0
	}
	block := int64(7 + slot)
	copy(d.blocks[block], frame)
}
func checkpoint(t *testing.T, d *testDevice, slot int) (storagewalcheckpointslot.State, storagewalcheckpointrecord.Record) {
	t.Helper()
	state, record, err := storagewalcheckpointslot.Inspect(d.blocks[7+slot][:storagewalcheckpointrecord.FrameBytes])
	if err != nil {
		t.Fatal(err)
	}
	return state, record
}
func cloneBlocks(blocks [][]byte) [][]byte {
	copyOf := make([][]byte, len(blocks))
	for i := range blocks {
		copyOf[i] = append([]byte(nil), blocks[i]...)
	}
	return copyOf
}

func TestInitializePublishesResettingFourBanksThenReady(t *testing.T) {
	d := newTestDevice()
	log, data, ckpt, frontier := testLayouts(d)
	got, err := Initialize(d, log, data, ckpt, frontier)
	if err != nil {
		t.Fatal(err)
	}
	if !got.Resetting.Confirmed || got.Resetting.Slot != 0 || !got.Prepared.Prepared || got.Prepared.ConfirmedCopies != 4 || !got.Ready.Confirmed || got.Ready.Slot != 1 {
		t.Fatalf("unexpected completed report: %+v", got)
	}
	if state, record := checkpoint(t, d, 0); state != storagewalcheckpointslot.Published || record != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 1}) {
		t.Fatalf("wrong initial checkpoint: state=%v record=%+v", state, record)
	}
	if state, record := checkpoint(t, d, 1); state != storagewalcheckpointslot.Published || record != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}) {
		t.Fatalf("wrong ready checkpoint: state=%v record=%+v", state, record)
	}
	frame, err := storagewalfrontierrecord.Encode(storagewalfrontierrecord.Record{Epoch: 1, Generation: 1})
	if err != nil {
		t.Fatal(err)
	}
	for slot := 0; slot < 4; slot++ {
		want := make([]byte, 64)
		copy(want, frame)
		if !reflect.DeepEqual(d.blocks[9+slot], want) {
			t.Fatalf("frontier slot %d differs", slot)
		}
	}
}

func TestInitializeReadyRetryReadsOnlyCheckpointAndPreservesProgress(t *testing.T) {
	d := newTestDevice()
	log, data, ckpt, frontier := testLayouts(d)
	if _, err := Initialize(d, log, data, ckpt, frontier); err != nil {
		t.Fatal(err)
	}
	d.blocks[6][0] = 0x55
	d.blocks[9][0] ^= 0x80
	writes, flushes, readStart := len(d.writes), d.flushes, len(d.reads)
	wantData, wantFrontier := append([]byte(nil), d.blocks[6]...), append([]byte(nil), d.blocks[9]...)
	got, err := Initialize(d, log, data, ckpt, frontier)
	if err != nil {
		t.Fatal(err)
	}
	if !got.Ready.Confirmed || !got.Ready.AlreadyCurrent || got.Ready.Slot != 1 {
		t.Fatalf("wrong idempotent report: %+v", got)
	}
	if len(d.writes) != writes || d.flushes != flushes || !reflect.DeepEqual(d.blocks[6], wantData) || !reflect.DeepEqual(d.blocks[9], wantFrontier) {
		t.Fatal("Ready retry changed media or performed a write/barrier")
	}
	if !reflect.DeepEqual(d.reads[readStart:], []int64{7, 8}) {
		t.Fatalf("Ready retry read outside checkpoint pages: %v", d.reads[readStart:])
	}
}

func TestInitializeResumesResettingAndPreservesAcknowledgedFrontier(t *testing.T) {
	for _, secondSlotStaged := range []bool{false, true} {
		t.Run(fmt.Sprintf("staged-%t", secondSlotStaged), func(t *testing.T) {
			d := newTestDevice()
			log, data, ckpt, frontier := testLayouts(d)
			setCheckpoint(t, d, 0, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 1}, false)
			if secondSlotStaged {
				setCheckpoint(t, d, 1, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}, true)
			}
			frame, _ := storagewalfrontierrecord.Encode(storagewalfrontierrecord.Record{Epoch: 1, Generation: 1})
			copy(d.blocks[9], frame)
			d.blocks[9][63] = 0x2a
			got, err := Initialize(d, log, data, ckpt, frontier)
			if err != nil {
				t.Fatal(err)
			}
			if got.Resetting != (storagewalcheckpointpublication.Receipt{}) || !got.Prepared.Prepared || !got.Ready.Confirmed {
				t.Fatalf("resume report: %+v", got)
			}
			if state, record := checkpoint(t, d, 1); state != storagewalcheckpointslot.Published || record.Phase != storagewalcheckpointrecord.Ready {
				t.Fatalf("Ready not published: %v %+v", state, record)
			}
		})
	}
}

func TestInitialFrontierMustBeZero(t *testing.T) {
	d := newTestDevice()
	log, data, ckpt, frontier := testLayouts(d)
	d.blocks[11][63] = 1
	before := cloneBlocks(d.blocks)
	got, err := Initialize(d, log, data, ckpt, frontier)
	if err != ErrInitialFrontierNonempty || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 || !reflect.DeepEqual(d.blocks, before) {
		t.Fatalf("dirty initial frontier was not refused before effects: report=%+v err=%v", got, err)
	}
	if !reflect.DeepEqual(d.reads, []int64{7, 8, 9, 10, 11}) {
		t.Fatalf("wrong read order before dirty refusal: %v", d.reads)
	}
}

func TestReadyRequiresAllFrontierCopies(t *testing.T) {
	d := newTestDevice()
	log, data, ckpt, frontier := testLayouts(d)
	d.failFlush = 4
	d.flushError = errors.New("frontier barrier stopped")
	got, err := Initialize(d, log, data, ckpt, frontier)
	if err != d.flushError || !got.Resetting.Confirmed || got.Prepared.Prepared || got.Prepared.ConfirmedCopies != 0 || got.Ready != (storagewalcheckpointpublication.Receipt{}) {
		t.Fatalf("Ready was published before frontier preparation completed: report=%+v err=%v", got, err)
	}
	if state, _ := checkpoint(t, d, 1); state != storagewalcheckpointslot.Vacant {
		t.Fatalf("Ready slot published on prep failure: %v", state)
	}
}

func TestUnexpectedCheckpointPairRefusesWithoutEffects(t *testing.T) {
	tests := []struct {
		name                            string
		first, second                   storagewalcheckpointrecord.Record
		firstPublished, secondPublished bool
	}{
		{"ready-in-zero", storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}, storagewalcheckpointrecord.Record{}, true, false},
		{"wrong-resetting-epoch", storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 2}, storagewalcheckpointrecord.Record{}, true, false},
		{"ready-before-resetting", storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 1}, true, true},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			d := newTestDevice()
			log, data, ckpt, frontier := testLayouts(d)
			if tc.firstPublished {
				setCheckpoint(t, d, 0, tc.first, false)
			}
			if tc.secondPublished {
				setCheckpoint(t, d, 1, tc.second, false)
			}
			before := cloneBlocks(d.blocks)
			got, err := Initialize(d, log, data, ckpt, frontier)
			if err != storagewalcheckpointpublication.ErrCheckpointOccupied || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 || !reflect.DeepEqual(d.blocks, before) {
				t.Fatalf("unexpected pair was not refused: %+v %v", got, err)
			}
		})
	}
}

func TestInitialFrontierReadRefusalsPreserveEffects(t *testing.T) {
	readFailure := errors.New("frontier read stopped")
	cases := []struct {
		name  string
		setup func(*testDevice)
		want  error
	}{
		{"read error", func(d *testDevice) { d.readErrorBlock = 11; d.readError = readFailure }, readFailure},
		{"wrong block width", func(d *testDevice) { d.badWidthBlock = 10 }, storagepageio.ErrBlockWidthMismatch},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			d := newTestDevice()
			tc.setup(d)
			log, data, ckpt, frontier := testLayouts(d)
			before := cloneBlocks(d.blocks)
			got, err := Initialize(d, log, data, ckpt, frontier)
			if err != tc.want || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 || !reflect.DeepEqual(d.blocks, before) {
				t.Fatalf("frontier refusal changed state: report=%+v err=%v", got, err)
			}
		})
	}
}

func TestCheckpointReadAndShapeRefusalsAreZero(t *testing.T) {
	readFailure := errors.New("checkpoint read stopped")
	cases := []struct {
		name  string
		setup func(*testDevice, *storagepagelayout.Layout)
		want  error
	}{
		{"invalid frontier shape", func(_ *testDevice, frontier *storagepagelayout.Layout) { frontier.PageCount = 3 }, nil},
		{"checkpoint read error", func(d *testDevice, _ *storagepagelayout.Layout) { d.readErrorBlock = 7; d.readError = readFailure }, readFailure},
		{"checkpoint padding", func(d *testDevice, _ *storagepagelayout.Layout) { d.blocks[7][63] = 1 }, storagewalcheckpointcapture.ErrCheckpointPadding},
		{"checkpoint guard", func(d *testDevice, _ *storagepagelayout.Layout) {
			d.blocks[7][storagewalcheckpointslot.GuardOffset] = 2
		}, storagewalcheckpointslot.ErrSlotGuard},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			d := newTestDevice()
			log, data, ckpt, frontier := testLayouts(d)
			tc.setup(d, &frontier)
			before := cloneBlocks(d.blocks)
			got, err := Initialize(d, log, data, ckpt, frontier)
			if err == nil || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 || !reflect.DeepEqual(d.blocks, before) {
				t.Fatalf("preflight refusal changed state: report=%+v err=%v", got, err)
			}
			if tc.want != nil && err != tc.want {
				t.Fatalf("wrong error identity: got %v want %v", err, tc.want)
			}
		})
	}
}

func TestInitializationAndReadyEffectReceiptsSurviveErrors(t *testing.T) {
	t.Run("resetting publication", func(t *testing.T) {
		d := newTestDevice()
		d.failFlush = 1
		d.flushError = errors.New("reset barrier")
		log, data, ckpt, frontier := testLayouts(d)
		got, err := Initialize(d, log, data, ckpt, frontier)
		if err != d.flushError || got.Resetting.Slot != 0 || got.Resetting.Attempted != storagewalcheckpointpublication.InvalidateGuard || got.Resetting.Confirmed || got.Prepared != (storagewalfrontierresetting.Report{}) || got.Ready != (storagewalcheckpointpublication.Receipt{}) {
			t.Fatalf("reset receipt was lost: %+v err=%v", got, err)
		}
	})
	t.Run("ready publication", func(t *testing.T) {
		d := newTestDevice()
		d.failFlush = 8
		d.flushError = errors.New("ready barrier")
		log, data, ckpt, frontier := testLayouts(d)
		got, err := Initialize(d, log, data, ckpt, frontier)
		if err != d.flushError || !got.Resetting.Confirmed || !got.Prepared.Prepared || got.Prepared.ConfirmedCopies != 4 || got.Ready.Slot != 1 || got.Ready.Attempted != storagewalcheckpointpublication.InvalidateGuard || got.Ready.Confirmed {
			t.Fatalf("ready receipt was lost: %+v err=%v", got, err)
		}
	})
}

func FuzzInitializeFreshReservations(f *testing.F) {
	for _, seed := range [][2]byte{{0, 0}, {1, 0}, {3, 2}, {255, 255}} {
		f.Add(seed[0], seed[1])
	}
	f.Fuzz(func(t *testing.T, failFlush, dirty byte) {
		d := newTestDevice()
		log, data, ckpt, frontier := testLayouts(d)
		if dirty&1 != 0 {
			d.blocks[9][0] = dirty
		}
		if failFlush > 0 {
			d.failFlush = int(failFlush%12) + 1
			d.flushError = errors.New("fuzz barrier")
		}
		before := cloneBlocks(d.blocks)
		got, err := Initialize(d, log, data, ckpt, frontier)
		if err == nil {
			if !got.Ready.Confirmed || got.Prepared.ConfirmedCopies != 4 {
				t.Fatalf("incomplete success: %+v", got)
			}
		} else if len(d.writes) == 0 && !reflect.DeepEqual(d.blocks, before) {
			t.Fatal("preflight refusal changed bytes")
		}
	})
}
