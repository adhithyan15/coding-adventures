package storagewalfrontierrecovery

import (
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection"
	storagewalfrontierbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection"
	storagewalfrontierepochadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-epoch-advance"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalfrontierreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reopen"
)

type testDevice struct {
	geometry       blockdevicecontract.Geometry
	blocks         [][]byte
	reads          []int64
	writes         []int64
	flushes        int
	failReadBlock  int64
	failRead       error
	badWidthBlock  int64
	failWrite      int
	failWriteError error
	failFlush      int
	failFlushError error
}

func newTestDevice() *testDevice {
	d := &testDevice{geometry: blockdevicecontract.Geometry{BlockCount: 80, BytesPerBlock: 64}, blocks: make([][]byte, 80), failReadBlock: -1, badWidthBlock: -1}
	for i := range d.blocks {
		d.blocks[i] = make([]byte, 64)
	}
	return d
}
func (d *testDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *testDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if block == d.failReadBlock && d.failRead != nil {
		return nil, d.failRead
	}
	if block == d.badWidthBlock {
		return []byte{0}, nil
	}
	return append([]byte(nil), d.blocks[block]...), nil
}
func (d *testDevice) WriteBlock(block int64, value []byte) error {
	d.writes = append(d.writes, block)
	if d.failWrite > 0 && len(d.writes) == d.failWrite {
		return d.failWriteError
	}
	copy(d.blocks[block], value)
	return nil
}
func (d *testDevice) Flush() error {
	d.flushes++
	if d.failFlush > 0 && d.flushes == d.failFlush {
		return d.failFlushError
	}
	return nil
}
func layouts(d *testDevice) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	g := d.geometry
	return storagepagelayout.Layout{Geometry: g, FirstBlock: 0, PageCount: 3, BlocksPerPage: 2},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 6, PageCount: 1, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 7, PageCount: 2, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 9, PageCount: 4, BlocksPerPage: 1}
}
func installCheckpoint(t *testing.T, d *testDevice, slot int, record storagewalcheckpointrecord.Record) {
	t.Helper()
	frame, err := storagewalcheckpointrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	copy(d.blocks[7+slot], frame)
}
func installBank(t *testing.T, d *testDevice, record storagewalfrontierrecord.Record) {
	t.Helper()
	frame, err := storagewalfrontierrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 4; i++ {
		copy(d.blocks[9+i], frame)
	}
}
func clone(blocks [][]byte) [][]byte {
	out := make([][]byte, len(blocks))
	for i := range blocks {
		out[i] = append([]byte(nil), blocks[i]...)
	}
	return out
}

func readyState(t *testing.T) (*testDevice, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	t.Helper()
	d := newTestDevice()
	log, data, checkpoint, frontier := layouts(d)
	installCheckpoint(t, d, 0, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1})
	installBank(t, d, storagewalfrontierrecord.Record{Epoch: 1, Generation: 1})
	return d, log, data, checkpoint, frontier
}
func resettingState(t *testing.T) (*testDevice, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	t.Helper()
	d := newTestDevice()
	log, data, checkpoint, frontier := layouts(d)
	installCheckpoint(t, d, 1, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 3, PreviousLSN: 5})
	return d, log, data, checkpoint, frontier
}

func TestRecoverRoutesReadyToReopen(t *testing.T) {
	d, log, data, checkpoint, frontier := readyState(t)
	got, err := Recover(d, log, data, checkpoint, frontier)
	if err != nil {
		t.Fatal(err)
	}
	if got.Observed.Slot != 0 || got.Observed.Record.Phase != storagewalcheckpointrecord.Ready || !got.Reopen.Ready || !reflect.DeepEqual(got.Advance, storagewalfrontierepochadvance.Report{}) || !got.Ready {
		t.Fatalf("wrong Ready route or report: %+v", got)
	}
}

func TestRecoverRoutesResettingToAdvance(t *testing.T) {
	d, log, data, checkpoint, frontier := resettingState(t)
	got, err := Recover(d, log, data, checkpoint, frontier)
	if err != nil {
		t.Fatal(err)
	}
	if got.Observed.Slot != 1 || got.Observed.Record != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 3, PreviousLSN: 5}) || !got.Advance.Ready.Confirmed || got.Advance.Ready.Slot != 0 || !reflect.DeepEqual(got.Reopen, storagewalfrontierreopen.Result{}) || !got.Ready {
		t.Fatalf("wrong Resetting route or report: %+v", got)
	}
	bank, err := storagewalfrontierbankselection.Select(3, [4][]byte{
		d.blocks[9][:storagewalfrontierrecord.FrameBytes], d.blocks[10][:storagewalfrontierrecord.FrameBytes],
		d.blocks[11][:storagewalfrontierrecord.FrameBytes], d.blocks[12][:storagewalfrontierrecord.FrameBytes],
	})
	if err != nil || bank.Matching != ([4]bool{true, true, true, true}) {
		t.Fatalf("advance did not prepare a complete frontier: %+v err=%v", bank, err)
	}
}

func TestRecoverPreflightErrorsReturnZeroBeforeEffects(t *testing.T) {
	t.Run("empty checkpoint", func(t *testing.T) {
		d := newTestDevice()
		log, data, checkpoint, frontier := layouts(d)
		before := clone(d.blocks)
		got, err := Recover(d, log, data, checkpoint, frontier)
		if err != storagewalcheckpointselection.ErrNoPublishedCheckpoint || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 || !reflect.DeepEqual(before, d.blocks) {
			t.Fatalf("empty authority result=%+v err=%v", got, err)
		}
	})
	t.Run("invalid layout", func(t *testing.T) {
		d := newTestDevice()
		log, data, checkpoint, frontier := layouts(d)
		frontier.FirstBlock = log.FirstBlock
		before := clone(d.blocks)
		got, err := Recover(d, log, data, checkpoint, frontier)
		if err == nil || !reflect.DeepEqual(got, Report{}) || len(d.reads) != 0 || len(d.writes) != 0 || !reflect.DeepEqual(before, d.blocks) {
			t.Fatalf("layout was not first: %+v err=%v", got, err)
		}
	})
	t.Run("checkpoint read error", func(t *testing.T) {
		d, log, data, checkpoint, frontier := readyState(t)
		failure := errors.New("checkpoint read")
		d.failReadBlock = 7
		d.failRead = failure
		before := clone(d.blocks)
		got, err := Recover(d, log, data, checkpoint, frontier)
		if err != failure || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 || !reflect.DeepEqual(before, d.blocks) {
			t.Fatalf("read error was not preserved: %+v err=%v", got, err)
		}
	})
	t.Run("conflicting authority", func(t *testing.T) {
		d, log, data, checkpoint, frontier := readyState(t)
		installCheckpoint(t, d, 1, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1, PreviousLSN: 8})
		before := clone(d.blocks)
		got, err := Recover(d, log, data, checkpoint, frontier)
		if err != storagewalcheckpointselection.ErrCheckpointConflict || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 || !reflect.DeepEqual(before, d.blocks) {
			t.Fatalf("conflict did not refuse without effects: %+v err=%v", got, err)
		}
	})
}

func TestRecoverPreservesSelectedReportWhenLowerPathRefuses(t *testing.T) {
	d, log, data, checkpoint, frontier := readyState(t)
	for i := 9; i < 13; i++ {
		for j := range d.blocks[i] {
			d.blocks[i][j] = 0
		}
	}
	before := clone(d.blocks)
	got, err := Recover(d, log, data, checkpoint, frontier)
	if err == nil || got.Observed.Record.Phase != storagewalcheckpointrecord.Ready || got.Ready || !reflect.DeepEqual(got.Advance, storagewalfrontierepochadvance.Report{}) || !reflect.DeepEqual(before, d.blocks) {
		t.Fatalf("lower Ready refusal lost observed authority or changed bytes: %+v err=%v", got, err)
	}
}

func TestRecoverResettingFailureRetainsAdvancePrefix(t *testing.T) {
	d, log, data, checkpoint, frontier := resettingState(t)
	d.failFlush = 1
	d.failFlushError = errors.New("advance clear barrier")
	got, err := Recover(d, log, data, checkpoint, frontier)
	if err != d.failFlushError || got.Ready || got.Observed.Record.Phase != storagewalcheckpointrecord.Resetting || got.Advance.Observed.Record != got.Observed.Record || !reflect.DeepEqual(got.Reopen, storagewalfrontierreopen.Result{}) {
		t.Fatalf("Resetting lower refusal did not retain selected prefix: %+v err=%v", got, err)
	}
}

func TestRecoverUsesCaptureAuthorityBeforeDispatch(t *testing.T) {
	d, log, data, checkpoint, frontier := readyState(t)
	d.badWidthBlock = 7
	before := clone(d.blocks)
	got, err := Recover(d, log, data, checkpoint, frontier)
	if !errors.Is(err, storagepageio.ErrBlockWidthMismatch) || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 || !reflect.DeepEqual(before, d.blocks) {
		t.Fatalf("capture width refusal did not precede routing: %+v err=%v", got, err)
	}
}

func FuzzRecoverPhaseDispatch(f *testing.F) {
	f.Add(uint8(0), uint8(0))
	f.Add(uint8(1), uint8(1))
	f.Add(uint8(2), uint8(0))
	f.Add(uint8(3), uint8(1))
	f.Fuzz(func(t *testing.T, phase, slot uint8) {
		d := newTestDevice()
		log, data, checkpoint, frontier := layouts(d)
		if phase%4 == 0 {
			installCheckpoint(t, d, int(slot%2), storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1})
			installBank(t, d, storagewalfrontierrecord.Record{Epoch: 1, Generation: 1})
		} else if phase%4 == 1 {
			installCheckpoint(t, d, int(slot%2), storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 1})
		} else if phase%4 == 2 {
			installCheckpoint(t, d, int(slot%2), storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1})
		} else {
			d.blocks[7][18] = 2
		}
		got, err := Recover(d, log, data, checkpoint, frontier)
		if err == nil && (!got.Ready || (got.Reopen.Ready == got.Advance.Ready.Confirmed)) {
			t.Fatalf("success did not identify exactly one route: %+v", got)
		}
		if err != nil && got.Ready {
			t.Fatalf("refusal reports ready: %+v err=%v", got, err)
		}
	})
}
