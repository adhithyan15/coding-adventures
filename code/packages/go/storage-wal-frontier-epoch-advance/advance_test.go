package storagewalfrontierepochadvance

import (
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointclear "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalfrontierreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reopen"
	storagewalfrontierresetting "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-resetting"
)

type tracedDevice struct {
	geometry    blockdevicecontract.Geometry
	blocks      [][]byte
	reads       []int64
	writes      []int64
	flushes     int
	failRead    int64
	readErr     error
	failWriteAt int
	writeErr    error
	failFlushAt int
	flushErr    error
}

func newDevice() *tracedDevice {
	d := &tracedDevice{
		geometry: blockdevicecontract.Geometry{BlockCount: 80, BytesPerBlock: 64},
		blocks:   make([][]byte, 80),
	}
	for i := range d.blocks {
		d.blocks[i] = make([]byte, 64)
	}
	d.failRead = -1
	for i := range d.blocks[8:10] {
		for j := range d.blocks[8+i] {
			d.blocks[8+i][j] = byte(31 + i + j)
		}
	}
	return d
}

func (d *tracedDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *tracedDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if block == d.failRead && d.readErr != nil {
		return nil, d.readErr
	}
	return append([]byte(nil), d.blocks[block]...), nil
}
func (d *tracedDevice) WriteBlock(block int64, value []byte) error {
	d.writes = append(d.writes, block)
	if d.failWriteAt != 0 && len(d.writes) == d.failWriteAt {
		return d.writeErr
	}
	copy(d.blocks[block], value)
	return nil
}
func (d *tracedDevice) Flush() error {
	d.flushes++
	if d.failFlushAt != 0 && d.flushes == d.failFlushAt {
		return d.flushErr
	}
	return nil
}

func layouts(d *tracedDevice) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	g := d.geometry
	return storagepagelayout.Layout{Geometry: g, FirstBlock: 0, PageCount: 4, BlocksPerPage: 2},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 8, PageCount: 2, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 10, PageCount: 2, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 12, PageCount: 4, BlocksPerPage: 1}
}

func putCheckpoint(t *testing.T, d *tracedDevice, record storagewalcheckpointrecord.Record) {
	t.Helper()
	frame, err := storagewalcheckpointslot.Stage(record)
	if err != nil {
		t.Fatal(err)
	}
	page := make([]byte, 64)
	copy(page, frame)
	page[storagewalcheckpointslot.GuardOffset] = 0
	copy(d.blocks[10], page)
	for i := range d.blocks[11] {
		d.blocks[11][i] = 0
	}
}

func putFrontier(t *testing.T, d *tracedDevice, record storagewalfrontierrecord.Record) {
	t.Helper()
	frame, err := storagewalfrontierrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	page := make([]byte, 64)
	copy(page, frame)
	for block := 12; block < 16; block++ {
		copy(d.blocks[block], page)
	}
}

func TestAdvanceCurrentReadyIsCheckpointOnlyAndWriteFree(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 9, PreviousLSN: 41})
	log, data, checkpoint, frontier := layouts(d)
	got, err := Advance(d, log, data, checkpoint, frontier, 9)
	want := Report{
		Observed: storagewalcheckpointselection.Selection{Slot: 0, Record: storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 9, PreviousLSN: 41}},
		Ready:    storagewalcheckpointpublication.Receipt{Slot: 0, Confirmed: true, AlreadyCurrent: true},
	}
	if err != nil || !reflect.DeepEqual(got, want) || len(d.writes) != 0 || d.flushes != 0 {
		t.Fatalf("current Ready transition=(%+v,%v), writes=%v flushes=%d", got, err, d.writes, d.flushes)
	}
	if !reflect.DeepEqual(d.reads, []int64{10, 11}) {
		t.Fatalf("current target read more than checkpoint: %v", d.reads)
	}
}

func TestAdvanceResettingTargetResumesWithoutOldFrontierReads(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 8, PreviousLSN: 27})
	for block := 12; block < 16; block++ {
		for i := range d.blocks[block] {
			d.blocks[block][i] = 0x5a
		}
	}
	// A Resetting retry clears the old suffix directly; it never parses it.
	d.blocks[0][0] = 0xde
	dataBefore := clone(d.blocks[8:10])
	log, data, checkpoint, frontier := layouts(d)
	got, err := Advance(d, log, data, checkpoint, frontier, 8)
	if err != nil {
		t.Fatal(err)
	}
	if got.Observed.Record != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 8, PreviousLSN: 27}) || !reflect.DeepEqual(got.Reopen, storagewalfrontierreopen.Result{}) || got.Resetting != (storagewalcheckpointpublication.Receipt{}) {
		t.Fatalf("resume read or republished old state: %+v", got)
	}
	if !got.Clear.Acknowledged || got.Clear.Checkpoint != got.Observed.Record || !got.Prepared.Prepared || got.Prepared.ConfirmedCopies != 4 || !got.Ready.Confirmed || got.Ready.AlreadyCurrent {
		t.Fatalf("incomplete transition report: %+v", got)
	}
	for _, block := range d.reads {
		if block >= 12 && block < 16 {
			t.Fatalf("Resetting resume read prior frontier block %d", block)
		}
	}
	if !reflect.DeepEqual(clone(d.blocks[8:10]), dataBefore) {
		t.Fatal("epoch advancement changed data bytes with no committed WAL")
	}
	for block := int64(0); block < log.PageCount*log.BlocksPerPage; block++ {
		if !reflect.DeepEqual(d.blocks[block], make([]byte, d.geometry.BytesPerBlock)) {
			t.Fatalf("Resetting resume did not clear the old WAL block %d", block)
		}
	}
	final := storagewalcheckpointcaptureForTest(t, d, log, data, checkpoint)
	want := storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 8, PreviousLSN: 27}
	if final.Record != want {
		t.Fatalf("final checkpoint %+v, want %+v", final.Record, want)
	}
}

func TestAdvanceEmptyReadyPredecessorUsesZeroFrontierRank(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 6, PreviousLSN: 42})
	putFrontier(t, d, storagewalfrontierrecord.Record{Epoch: 6, Generation: 1, LastCommitLSN: 0})
	log, data, checkpoint, frontier := layouts(d)
	got, err := Advance(d, log, data, checkpoint, frontier, 7)
	if err != nil {
		t.Fatal(err)
	}
	if !got.Reopen.Ready || got.Reopen.Snapshot.Checkpoint.Record != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 6, PreviousLSN: 42}) || got.Reopen.Snapshot.Frontier.Record.LastCommitLSN != 0 {
		t.Fatalf("empty predecessor was not reopened at rank zero: %+v", got.Reopen)
	}
	if !got.Resetting.Confirmed || !got.Clear.Acknowledged || !got.Prepared.Prepared || !got.Ready.Confirmed {
		t.Fatalf("missing stage receipt: %+v", got)
	}
	if got.Clear.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 7, PreviousLSN: 0}) {
		t.Fatalf("inherited old checkpoint rank instead of frontier rank: %+v", got.Clear.Checkpoint)
	}
	if final := storagewalcheckpointcaptureForTest(t, d, log, data, checkpoint); final.Record != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 7, PreviousLSN: 0}) {
		t.Fatalf("final ready checkpoint=%+v", final)
	}
}

func TestAdvanceOrderRefusalIsZeroAndPrecedesRecovery(t *testing.T) {
	for _, tc := range []struct {
		name   string
		record storagewalcheckpointrecord.Record
		target uint64
	}{
		{"skipped Ready epoch", storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 5}, 7},
		{"wrong Resetting epoch", storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 5, PreviousLSN: 9}, 6},
	} {
		t.Run(tc.name, func(t *testing.T) {
			d := newDevice()
			putCheckpoint(t, d, tc.record)
			log, data, checkpoint, frontier := layouts(d)
			got, err := Advance(d, log, data, checkpoint, frontier, tc.target)
			if err != storagewalcheckpointadvance.ErrCheckpointOrder || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 || !reflect.DeepEqual(d.reads, []int64{10, 11}) {
				t.Fatalf("order refusal=(%+v,%v), reads=%v writes=%v flushes=%d", got, err, d.reads, d.writes, d.flushes)
			}
		})
	}
}

func TestAdvanceRequiresFourBankAcknowledgementsBeforeReady(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 8, PreviousLSN: 0})
	log, data, checkpoint, frontier := layouts(d)
	got, err := Advance(d, log, data, checkpoint, frontier, 8)
	if err != nil || !got.Prepared.Prepared || got.Prepared.ConfirmedCopies != 4 || !got.Ready.Confirmed {
		t.Fatalf("Ready without four acknowledged copies: report=%+v err=%v", got, err)
	}
}

func TestAdvanceRejectsTargetBoundsBeforeReading(t *testing.T) {
	for _, target := range []uint64{0, maxPortableEpoch + 1} {
		d := newDevice()
		log, data, checkpoint, frontier := layouts(d)
		got, err := Advance(d, log, data, checkpoint, frontier, target)
		if err != storagewalcheckpointadvance.ErrTargetEpoch || !reflect.DeepEqual(got, Report{}) || len(d.reads) != 0 || len(d.writes) != 0 || d.flushes != 0 {
			t.Fatalf("target %d refusal=(%+v,%v) reads=%v writes=%v", target, got, err, d.reads, d.writes)
		}
	}
}

func TestAdvanceLayoutAndCheckpointReadRefusalsReturnZeroReport(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 8})
	log, data, checkpoint, frontier := layouts(d)
	frontier.FirstBlock = log.FirstBlock
	got, err := Advance(d, log, data, checkpoint, frontier, 8)
	if err == nil || !reflect.DeepEqual(got, Report{}) || len(d.reads) != 0 || len(d.writes) != 0 || d.flushes != 0 {
		t.Fatalf("invalid layouts did not refuse before reads: report=%+v err=%v reads=%v", got, err, d.reads)
	}

	d = newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 8})
	log, data, checkpoint, frontier = layouts(d)
	readFailure := errors.New("checkpoint read refused")
	d.failRead, d.readErr = 10, readFailure
	got, err = Advance(d, log, data, checkpoint, frontier, 8)
	if err != readFailure || !reflect.DeepEqual(got, Report{}) || len(d.writes) != 0 || d.flushes != 0 {
		t.Fatalf("checkpoint capture refusal=(%+v,%v) writes=%v", got, err, d.writes)
	}
}

func TestAdvanceReopenRefusalRetainsObservedAndStopsBeforeCheckpointWrites(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 6, PreviousLSN: 4})
	log, data, checkpoint, frontier := layouts(d)
	got, err := Advance(d, log, data, checkpoint, frontier, 7)
	if err == nil || got.Observed.Record.Epoch != 6 || got.Reopen.Ready || got.Resetting != (storagewalcheckpointpublication.Receipt{}) || len(d.writes) != 0 || d.flushes != 0 {
		t.Fatalf("failed reopen effects/report: report=%+v err=%v writes=%v flushes=%d", got, err, d.writes, d.flushes)
	}
}

func TestAdvanceResettingPublicationFailurePreservesReopenReceipt(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 6, PreviousLSN: 4})
	putFrontier(t, d, storagewalfrontierrecord.Record{Epoch: 6, Generation: 1})
	d.flushErr = errors.New("resetting barrier refused")
	d.failFlushAt = 2 // Reopen's suffix clear is first; Resetting guard is second.
	log, data, checkpoint, frontier := layouts(d)
	got, err := Advance(d, log, data, checkpoint, frontier, 7)
	if err != d.flushErr || !got.Reopen.Ready || got.Resetting.Confirmed || got.Resetting.Attempted != storagewalcheckpointpublication.InvalidateGuard || got.Clear != (storagewalcheckpointclear.Receipt{}) || got.Prepared != (storagewalfrontierresetting.Report{}) || got.Ready != (storagewalcheckpointpublication.Receipt{}) {
		t.Fatalf("Resetting failure lost stage receipts: report=%+v err=%v", got, err)
	}
}

func TestAdvanceClearFailureRetainsResettingReceiptOnly(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 8, PreviousLSN: 15})
	d.writeErr = errors.New("clear write refused")
	d.failWriteAt = 1
	log, data, checkpoint, frontier := layouts(d)
	got, err := Advance(d, log, data, checkpoint, frontier, 8)
	if err != d.writeErr || !reflect.DeepEqual(got.Observed.Record, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 8, PreviousLSN: 15}) || got.Clear.Acknowledged || got.Clear.BlocksWritten != 0 || got.Prepared != (storagewalfrontierresetting.Report{}) || got.Ready != (storagewalcheckpointpublication.Receipt{}) {
		t.Fatalf("clear refusal report=%+v err=%v", got, err)
	}
}

func TestAdvancePreparationFailureRetainsClearedReceipt(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 8})
	d.flushErr = errors.New("first frontier barrier refused")
	d.failFlushAt = 2 // First flush clears the old WAL; second prepares bank slot zero.
	log, data, checkpoint, frontier := layouts(d)
	got, err := Advance(d, log, data, checkpoint, frontier, 8)
	if err != d.flushErr || !got.Clear.Acknowledged || got.Prepared.Prepared || got.Prepared.ConfirmedCopies != 0 || !got.Prepared.Attempted || got.Prepared.LastSlot != 0 || got.Ready != (storagewalcheckpointpublication.Receipt{}) {
		t.Fatalf("frontier preparation failure report=%+v err=%v", got, err)
	}
}

func TestAdvanceReadyPublicationFailureRetainsFourBankReceipt(t *testing.T) {
	d := newDevice()
	putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 8, PreviousLSN: 15})
	d.flushErr = errors.New("ready barrier refused")
	d.failFlushAt = 8 // Clear, four bank barriers, then the three checkpoint barriers.
	log, data, checkpoint, frontier := layouts(d)
	got, err := Advance(d, log, data, checkpoint, frontier, 8)
	if err != d.flushErr || !got.Clear.Acknowledged || !got.Prepared.Prepared || got.Prepared.ConfirmedCopies != 4 || got.Ready.Confirmed || got.Ready.Attempted != storagewalcheckpointpublication.PublishGuard {
		t.Fatalf("Ready publication failure report=%+v err=%v", got, err)
	}
}

func FuzzAdvanceTargetPhase(f *testing.F) {
	f.Add(uint8(storagewalcheckpointrecord.Resetting), uint64(7), uint64(7))
	f.Add(uint8(storagewalcheckpointrecord.Ready), uint64(7), uint64(8))
	f.Add(uint8(storagewalcheckpointrecord.Ready), uint64(7), uint64(9))
	f.Fuzz(func(t *testing.T, phase uint8, epoch, target uint64) {
		if epoch == 0 || epoch > maxPortableEpoch || target == 0 || target > maxPortableEpoch {
			return
		}
		if phase != uint8(storagewalcheckpointrecord.Ready) && phase != uint8(storagewalcheckpointrecord.Resetting) {
			return
		}
		d := newDevice()
		putCheckpoint(t, d, storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Phase(phase), Epoch: epoch})
		log, data, checkpoint, frontier := layouts(d)
		got, err := Advance(d, log, data, checkpoint, frontier, target)
		if err == nil && !got.Ready.Confirmed {
			t.Fatalf("successful transition lacks Ready receipt: %+v", got)
		}
		if errors.Is(err, storagewalcheckpointadvance.ErrTargetEpoch) && !reflect.DeepEqual(got, Report{}) {
			t.Fatalf("target refusal returned evidence: %+v", got)
		}
	})
}

func storagewalcheckpointcaptureForTest(t *testing.T, d *tracedDevice, log, data, checkpoint storagepagelayout.Layout) storagewalcheckpointselection.Selection {
	t.Helper()
	captured, err := storagewalcheckpointcapture.Capture(d, log, data, checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	return captured.Selection
}

func clone(blocks [][]byte) [][]byte {
	result := make([][]byte, len(blocks))
	for i, block := range blocks {
		result[i] = append([]byte(nil), block...)
	}
	return result
}
