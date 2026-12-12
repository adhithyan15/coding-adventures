package storagewalreadycapture

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
)

const testMaxPortableEpoch uint64 = 9_007_199_254_740_991

var errRead = errors.New("injected read error")

type observedDevice struct {
	base            blockdevicecontract.Device
	reads           []int64
	writes, flushes int
	failBlock       int64
	shortBlock      int64
}

func (d *observedDevice) Geometry() blockdevicecontract.Geometry { return d.base.Geometry() }
func (d *observedDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if block == d.failBlock {
		return nil, errRead
	}
	contents, err := d.base.ReadBlock(block)
	if err == nil && block == d.shortBlock {
		return contents[:len(contents)-1], nil
	}
	return contents, err
}
func (d *observedDevice) WriteBlock(block int64, data []byte) error {
	d.writes++
	return d.base.WriteBlock(block, data)
}
func (d *observedDevice) Flush() error { d.flushes++; return d.base.Flush() }

func layouts(g blockdevicecontract.Geometry) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	return storagepagelayout.Layout{Geometry: g, FirstBlock: 0, PageCount: 3, BlocksPerPage: 2},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 6, PageCount: 1, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: g, FirstBlock: 7, PageCount: 2, BlocksPerPage: 1}
}

func newFixture(t *testing.T, checkpoint [2]storagewalcheckpointrecord.Record, logRecords []storagewalrecord.Record, damagedAt int) (blockdevicecontract.Device, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	t.Helper()
	g := blockdevicecontract.Geometry{BlockCount: 16, BytesPerBlock: 64}
	base, err := memoryblockdevice.New(g)
	if err != nil {
		t.Fatal(err)
	}
	log, data, cp := layouts(g)
	pager, err := storagepageio.Open(base, cp)
	if err != nil {
		t.Fatal(err)
	}
	for i, r := range checkpoint {
		frame, e := storagewalcheckpointslot.Stage(r)
		if e != nil {
			t.Fatal(e)
		}
		frame[storagewalcheckpointslot.GuardOffset] = 0
		page := make([]byte, 64)
		copy(page, frame)
		if _, e = pager.WritePage(int64(i), page); e != nil {
			t.Fatal(e)
		}
	}
	if err := pager.Flush(); err != nil {
		t.Fatal(err)
	}
	walPager, err := storagepageio.Open(base, log)
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 3; i++ {
		page := make([]byte, 128)
		if i == damagedAt {
			page[0] = 0x7f
		} else if i < len(logRecords) {
			page, err = storagewalpageslot.EncodePage(128, logRecords[i])
			if err != nil {
				t.Fatal(err)
			}
		}
		if _, err = walPager.WritePage(int64(i), page); err != nil {
			t.Fatal(err)
		}
	}
	if err := walPager.Flush(); err != nil {
		t.Fatal(err)
	}
	return base, log, data, cp
}

func ready(epoch, rank uint64) storagewalcheckpointrecord.Record {
	return storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: epoch, PreviousLSN: rank}
}
func resetting(epoch, rank uint64) storagewalcheckpointrecord.Record {
	return storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: epoch, PreviousLSN: rank}
}
func validRecords() []storagewalrecord.Record {
	return []storagewalrecord.Record{
		{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 9},
		{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 9, PageID: 3, Image: []byte{1, 2, 3, 4, 5, 6, 7, 8}},
		{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 9},
	}
}

func TestCaptureSelectsEitherReadySlotThenReadsWholeWALInOrder(t *testing.T) {
	for _, tc := range []struct {
		name  string
		slots [2]storagewalcheckpointrecord.Record
	}{
		{"ready-slot-zero", [2]storagewalcheckpointrecord.Record{ready(8, 2), resetting(7, 2)}},
		{"ready-slot-one", [2]storagewalcheckpointrecord.Record{resetting(7, 2), ready(8, 2)}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			base, log, data, cp := newFixture(t, tc.slots, validRecords(), -1)
			device := &observedDevice{base: base, failBlock: -1, shortBlock: -1}
			got, err := Capture(device, log, data, cp, 8)
			if err != nil || got.Checkpoint != ready(8, 2) || got.Scan.Tail != storagewalscan.Full || got.Scan.TailPage != 3 || len(got.Scan.Records) != 3 {
				t.Fatalf("capture=(%+v,%v)", got, err)
			}
			wantReads := []int64{7, 8, 0, 1, 2, 3, 4, 5}
			if !reflect.DeepEqual(device.reads, wantReads) {
				t.Fatalf("read order=%v want %v", device.reads, wantReads)
			}
			if device.writes != 0 || device.flushes != 0 {
				t.Fatalf("read-only capture wrote/flushed %d/%d", device.writes, device.flushes)
			}
			original := bytes.Clone(got.Scan.Records[1].Image)
			got.Scan.Records[1].Image[0] ^= 0xff
			again, err := Capture(&observedDevice{base: base, failBlock: -1, shortBlock: -1}, log, data, cp, 8)
			if err != nil || !bytes.Equal(again.Scan.Records[1].Image, original) {
				t.Fatal("scan image was not detached")
			}
		})
	}
}

func TestCaptureAllowsEmptyAndCleanVacantSuffix(t *testing.T) {
	for _, tc := range []struct {
		name     string
		records  []storagewalrecord.Record
		wantTail storagewalscan.TailKind
		wantPage int64
	}{
		{"empty", nil, storagewalscan.Vacant, 0},
		{"clean-suffix", validRecords()[:1], storagewalscan.Vacant, 1},
	} {
		t.Run(tc.name, func(t *testing.T) {
			base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(2, 0), resetting(1, 0)}, tc.records, -1)
			got, err := Capture(&observedDevice{base: base, failBlock: -1, shortBlock: -1}, log, data, cp, 2)
			if err != nil || got.Scan.Tail != tc.wantTail || got.Scan.TailPage != tc.wantPage || len(got.Scan.Records) != len(tc.records) {
				t.Fatalf("capture=(%+v,%v)", got, err)
			}
		})
	}
}

func TestCaptureAcceptsPortableMaximumEpoch(t *testing.T) {
	base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(testMaxPortableEpoch, 0), resetting(testMaxPortableEpoch-1, 0)}, nil, -1)
	got, err := Capture(&observedDevice{base: base, failBlock: -1, shortBlock: -1}, log, data, cp, testMaxPortableEpoch)
	if err != nil || got.Checkpoint != ready(testMaxPortableEpoch, 0) || got.Scan.Tail != storagewalscan.Vacant {
		t.Fatalf("portable max epoch=(%+v,%v)", got, err)
	}
}

func TestCaptureValidatesEpochAndCheckpointBeforeReadingWAL(t *testing.T) {
	base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(5, 0), resetting(4, 0)}, nil, -1)
	for _, epoch := range []uint64{0, testMaxPortableEpoch + 1} {
		device := &observedDevice{base: base, failBlock: -1, shortBlock: -1}
		got, err := Capture(device, log, data, cp, epoch)
		if err != storagewalreadycommit.ErrInvalidEpoch || !reflect.DeepEqual(got, Snapshot{}) || len(device.reads) != 0 {
			t.Fatalf("invalid epoch %d=(%+v,%v), reads=%v", epoch, got, err, device.reads)
		}
	}
	for _, tc := range []struct {
		name      string
		selected  storagewalcheckpointrecord.Record
		epoch     uint64
		want      error
		wantReads []int64
	}{
		{"resetting-before-mismatch", resetting(7, 0), 6, storagewalreadycommit.ErrCheckpointResetting, []int64{7, 8}},
		{"stale-ready", ready(7, 0), 6, storagewalreadycommit.ErrCheckpointEpoch, []int64{7, 8}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{tc.selected, resetting(1, 0)}, nil, -1)
			device := &observedDevice{base: base, failBlock: -1, shortBlock: -1}
			got, err := Capture(device, log, data, cp, tc.epoch)
			if err != tc.want || !reflect.DeepEqual(got, Snapshot{}) || !reflect.DeepEqual(device.reads, tc.wantReads) {
				t.Fatalf("refusal=(%+v,%v), reads=%v want=%v", got, err, device.reads, tc.wantReads)
			}
			if device.writes != 0 || device.flushes != 0 {
				t.Fatal("refusal caused effects")
			}
		})
	}
}

func TestCapturePreservesCheckpointAndLogReadErrors(t *testing.T) {
	base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(3, 0), resetting(2, 0)}, nil, -1)
	for _, block := range []int64{7, 8, 0, 1, 2, 3, 4, 5} {
		device := &observedDevice{base: base, failBlock: block, shortBlock: -1}
		got, err := Capture(device, log, data, cp, 3)
		if err != errRead || !reflect.DeepEqual(got, Snapshot{}) {
			t.Fatalf("block %d=(%+v,%v)", block, got, err)
		}
		if device.writes != 0 || device.flushes != 0 {
			t.Fatalf("failure at %d caused effects", block)
		}
	}
}

func TestCapturePreservesShortBlockWidthsAtEveryRead(t *testing.T) {
	base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(3, 0), resetting(2, 0)}, nil, -1)
	for _, block := range []int64{7, 8, 0, 1, 2, 3, 4, 5} {
		device := &observedDevice{base: base, failBlock: -1, shortBlock: block}
		got, err := Capture(device, log, data, cp, 3)
		if err != storagepageio.ErrBlockWidthMismatch || !reflect.DeepEqual(got, Snapshot{}) {
			t.Fatalf("short block %d=(%+v,%v)", block, got, err)
		}
		if device.writes != 0 || device.flushes != 0 {
			t.Fatalf("short block at %d caused effects", block)
		}
	}
}

func TestCaptureMalformedCheckpointSelectionStopsBeforeWAL(t *testing.T) {
	base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(3, 0), resetting(2, 0)}, nil, -1)
	slotPage, err := base.ReadBlock(7)
	if err != nil {
		t.Fatal(err)
	}
	slotPage[storagewalcheckpointslot.GuardOffset] = 0xff
	if err := base.WriteBlock(7, slotPage); err != nil {
		t.Fatal(err)
	}
	if err := base.Flush(); err != nil {
		t.Fatal(err)
	}
	device := &observedDevice{base: base, failBlock: -1, shortBlock: -1}
	got, err := Capture(device, log, data, cp, 3)
	if err != storagewalcheckpointslot.ErrSlotGuard || !reflect.DeepEqual(got, Snapshot{}) || !reflect.DeepEqual(device.reads, []int64{7, 8}) {
		t.Fatalf("malformed checkpoint=(%+v,%v), reads=%v", got, err, device.reads)
	}
}

func TestCaptureReturnsExactDamagedTailError(t *testing.T) {
	base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(3, 0), resetting(2, 0)}, validRecords()[:1], 1)
	got, err := Capture(&observedDevice{base: base, failBlock: -1, shortBlock: -1}, log, data, cp, 3)
	var damaged *storagewalappend.DamagedTailError
	if !errors.As(err, &damaged) || damaged.Page != 1 || damaged.Cause != storagewalpageslot.ErrSlotFrameLength || !reflect.DeepEqual(got, Snapshot{}) {
		t.Fatalf("damaged capture=(%+v,%#v)", got, err)
	}
}

func TestCaptureReturnsLowerSequenceRefusalAsZeroSnapshot(t *testing.T) {
	records := validRecords()
	records[0].LSN = 2
	base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(3, 0), resetting(2, 0)}, records, -1)
	got, err := Capture(&observedDevice{base: base, failBlock: -1, shortBlock: -1}, log, data, cp, 3)
	if err != storagewalscan.ErrSequence || !reflect.DeepEqual(got, Snapshot{}) {
		t.Fatalf("sequence capture=(%+v,%v)", got, err)
	}
}

func TestCaptureSelectionRefusalStopsBeforeWAL(t *testing.T) {
	base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(3, 0), ready(3, 1)}, nil, -1)
	device := &observedDevice{base: base, failBlock: -1, shortBlock: -1}
	got, err := Capture(device, log, data, cp, 3)
	if err == nil || !reflect.DeepEqual(got, Snapshot{}) || !reflect.DeepEqual(device.reads, []int64{7, 8}) {
		t.Fatalf("selection refusal=(%+v,%v), reads=%v", got, err, device.reads)
	}
}

func FuzzCaptureReadyWAL(f *testing.F) {
	for _, seed := range [][]byte{{}, {1}, {1, 2, 3}, {0xff, 0, 1, 2}, {2, 1, 0, 3}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 32 {
			t.Skip()
		}
		epoch := uint64(2)
		if len(raw) > 0 {
			epoch = uint64(raw[0]%254) + 2
		}
		records := []storagewalrecord.Record(nil)
		if len(raw) > 1 && raw[1]&1 != 0 {
			records = validRecords()[:1]
		}
		base, log, data, cp := newFixture(t, [2]storagewalcheckpointrecord.Record{ready(epoch, 0), resetting(epoch-1, 0)}, records, -1)
		device := &observedDevice{base: base, failBlock: -1, shortBlock: -1}
		got, err := Capture(device, log, data, cp, epoch)
		if err != nil || got.Checkpoint != ready(epoch, 0) || len(got.Scan.Records) != len(records) || device.writes != 0 || device.flushes != 0 {
			t.Fatalf("capture=%+v err=%v raw=%x", got, err, raw)
		}
	})
}
