package storagewalfrontierbankpublication

import (
	"bytes"
	"errors"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddsparseblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device"
	hddwritecrashcuts "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts"
	hddwritebackcache "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontierbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

var errTestIO = errors.New("test io error")

type memoryDevice struct {
	geometry  blockdevicecontract.Geometry
	blocks    map[int64][]byte
	writes    []int64
	flushes   int
	failWrite int64
	failFlush int
	readErr   error
}

func (d *memoryDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *memoryDevice) ReadBlock(block int64) ([]byte, error) {
	if d.readErr != nil {
		return nil, d.readErr
	}
	return bytes.Clone(d.blocks[block]), nil
}
func (d *memoryDevice) WriteBlock(block int64, data []byte) error {
	d.writes = append(d.writes, block)
	if block == d.failWrite {
		return errTestIO
	}
	d.blocks[block] = bytes.Clone(data)
	return nil
}
func (d *memoryDevice) Flush() error {
	d.flushes++
	if d.flushes == d.failFlush {
		return errTestIO
	}
	return nil
}

func layouts(width, blocks int64) (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	ceil := func(n int64) int64 { return 1 + (n-1)/width }
	g := blockdevicecontract.Geometry{BlockCount: blocks, BytesPerBlock: width}
	logSize := ceil(48 + width)
	log := storagepagelayout.Layout{Geometry: g, FirstBlock: 0, PageCount: 3, BlocksPerPage: logSize}
	data := storagepagelayout.Layout{Geometry: g, FirstBlock: 3 * logSize, PageCount: 1, BlocksPerPage: 1}
	checkpoint := storagepagelayout.Layout{Geometry: g, FirstBlock: data.FirstBlock + 1, PageCount: 2, BlocksPerPage: ceil(40)}
	frontier := storagepagelayout.Layout{Geometry: g, FirstBlock: checkpoint.FirstBlock + checkpoint.PageCount*checkpoint.BlocksPerPage, PageCount: 4, BlocksPerPage: ceil(storagewalfrontierrecord.FrameBytes)}
	return log, data, checkpoint, frontier
}

func recordPage(layout storagepagelayout.Layout, record storagewalfrontierrecord.Record) []byte {
	page := make([]byte, int(layout.BlocksPerPage*layout.Geometry.BytesPerBlock))
	frame, _ := storagewalfrontierrecord.Encode(record)
	copy(page, frame)
	return page
}

func newDevice(layout storagepagelayout.Layout, records [4]storagewalfrontierrecord.Record) *memoryDevice {
	d := &memoryDevice{geometry: layout.Geometry, blocks: make(map[int64][]byte), failWrite: -1}
	for slot, record := range records {
		page := recordPage(layout, record)
		for offset := int64(0); offset < layout.BlocksPerPage; offset++ {
			start := int(offset * layout.Geometry.BytesPerBlock)
			end := start + int(layout.Geometry.BytesPerBlock)
			d.blocks[layout.FirstBlock+int64(slot)*layout.BlocksPerPage+offset] = bytes.Clone(page[start:end])
		}
	}
	return d
}

func records() (storagewalfrontierrecord.Record, storagewalfrontierrecord.Record) {
	return storagewalfrontierrecord.Record{Epoch: 7, Generation: 5, LastCommitLSN: 19}, storagewalfrontierrecord.Record{Epoch: 7, Generation: 4, LastCommitLSN: 12}
}

func TestPublishCompletesSlotsInOrder(t *testing.T) {
	log, data, checkpoint, frontier := layouts(13, 64)
	old, _ := records()
	device := newDevice(frontier, [4]storagewalfrontierrecord.Record{old, old, old, old})
	got, err := Publish(device, log, data, checkpoint, frontier, old, 23)
	wantObserved := storagewalfrontierbankselection.Selection{Record: old, Bank: 0, Matching: [4]bool{true, true, true, true}}
	wantProposed := storagewalfrontierrecord.Record{Epoch: 7, Generation: 6, LastCommitLSN: 23}
	if err != nil || got.Observed != wantObserved || got.Proposed != wantProposed || got.ConfirmedCopies != 4 || !got.Attempted || got.LastSlot != 3 || got.WrittenBlocks != frontier.BlocksPerPage || !got.Published {
		t.Fatalf("publish=(%+v,%v)", got, err)
	}
	if len(device.writes) != 4*int(frontier.BlocksPerPage) || device.flushes != 4 {
		t.Fatalf("writes=%v flushes=%d", device.writes, device.flushes)
	}
	for slot := int64(0); slot < 4; slot++ {
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			if device.writes[slot*frontier.BlocksPerPage+offset] != frontier.FirstBlock+slot*frontier.BlocksPerPage+offset {
				t.Fatalf("write order=%v", device.writes)
			}
		}
	}
	page := recordPage(frontier, wantProposed)
	for slot := int64(0); slot < 4; slot++ {
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			start := int(offset * frontier.Geometry.BytesPerBlock)
			end := start + int(frontier.Geometry.BytesPerBlock)
			if !bytes.Equal(device.blocks[frontier.FirstBlock+slot*frontier.BlocksPerPage+offset], page[start:end]) {
				t.Fatalf("slot %d block %d differs", slot, offset)
			}
		}
	}
}

func TestPublishPreflightRefusalsHaveNoEffects(t *testing.T) {
	log, data, checkpoint, frontier := layouts(8, 64)
	old, older := records()
	t.Run("all copies need reconciliation before generation", func(t *testing.T) {
		device := newDevice(frontier, [4]storagewalfrontierrecord.Record{old, old, older, old})
		got, err := Publish(device, log, data, checkpoint, frontier, old, 23)
		if got != (Report{}) || err != ErrReconcileRequired || len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("got=(%+v,%v) effects=%v/%d", got, err, device.writes, device.flushes)
		}
	})
	t.Run("generation exhaustion precedes rank", func(t *testing.T) {
		max := old
		max.Generation = maxPortable
		prior := old
		prior.Generation = maxPortable - 1
		prior.LastCommitLSN = 12
		device := newDevice(frontier, [4]storagewalfrontierrecord.Record{max, max, max, max})
		got, err := Publish(device, log, data, checkpoint, frontier, max, max.LastCommitLSN)
		if got != (Report{}) || err != ErrGenerationExhausted || len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("got=(%+v,%v) effects=%v/%d", got, err, device.writes, device.flushes)
		}
	})
	for _, rank := range []uint64{old.LastCommitLSN, old.LastCommitLSN - 1, maxPortable + 1, 1} {
		t.Run("invalid-rank", func(t *testing.T) {
			device := newDevice(frontier, [4]storagewalfrontierrecord.Record{old, old, old, old})
			got, err := Publish(device, log, data, checkpoint, frontier, old, rank)
			if got != (Report{}) || err != ErrCommitLSN || len(device.writes) != 0 || device.flushes != 0 {
				t.Fatalf("rank %d got=(%+v,%v)", rank, got, err)
			}
		})
	}
	t.Run("stale expected", func(t *testing.T) {
		device := newDevice(frontier, [4]storagewalfrontierrecord.Record{old, old, old, old})
		wrong := old
		wrong.LastCommitLSN++
		got, err := Publish(device, log, data, checkpoint, frontier, wrong, 23)
		if got != (Report{}) || err != ErrFrontierChanged || len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("got=(%+v,%v)", got, err)
		}
	})
	t.Run("capture error", func(t *testing.T) {
		device := newDevice(frontier, [4]storagewalfrontierrecord.Record{old, old, old, old})
		device.readErr = errTestIO
		got, err := Publish(device, log, data, checkpoint, frontier, old, 23)
		if got != (Report{}) || err != errTestIO || len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("got=(%+v,%v)", got, err)
		}
	})
}

func TestPublishWritesAndFlushesStopAtFirstError(t *testing.T) {
	log, data, checkpoint, frontier := layouts(13, 64)
	old, _ := records()
	for failure := 0; failure < 4; failure++ {
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			t.Run("write-prefix", func(t *testing.T) {
				device := newDevice(frontier, [4]storagewalfrontierrecord.Record{old, old, old, old})
				device.failWrite = frontier.FirstBlock + int64(failure)*frontier.BlocksPerPage + offset
				got, err := Publish(device, log, data, checkpoint, frontier, old, 23)
				want := Report{Observed: storagewalfrontierbankselection.Selection{Record: old, Bank: 0, Matching: [4]bool{true, true, true, true}}, Proposed: storagewalfrontierrecord.Record{Epoch: 7, Generation: 6, LastCommitLSN: 23}, Attempted: true, LastSlot: int64(failure), WrittenBlocks: offset, ConfirmedCopies: failure}
				if err != errTestIO || got != want || device.flushes != failure {
					t.Fatalf("failure %d/%d got=(%+v,%v) flushes=%d want=%+v", failure, offset, got, err, device.flushes, want)
				}
			})
		}
	}
	for failure := 1; failure <= 4; failure++ {
		t.Run("flush", func(t *testing.T) {
			device := newDevice(frontier, [4]storagewalfrontierrecord.Record{old, old, old, old})
			device.failFlush = failure
			got, err := Publish(device, log, data, checkpoint, frontier, old, 23)
			want := Report{Observed: storagewalfrontierbankselection.Selection{Record: old, Bank: 0, Matching: [4]bool{true, true, true, true}}, Proposed: storagewalfrontierrecord.Record{Epoch: 7, Generation: 6, LastCommitLSN: 23}, Attempted: true, LastSlot: int64(failure - 1), WrittenBlocks: frontier.BlocksPerPage, ConfirmedCopies: failure - 1}
			if err != errTestIO || got != want || device.flushes != failure {
				t.Fatalf("flush %d=(%+v,%v) flushes=%d want=%+v", failure, got, err, device.flushes, want)
			}
		})
	}
}

type timedFlushDevice struct {
	device  *hddsparseblockdevice.Device
	cuts    []hddwritebackcache.BarrierCut
	flushes int
}

func (d *timedFlushDevice) Geometry() blockdevicecontract.Geometry { return d.device.Geometry() }
func (d *timedFlushDevice) ReadBlock(block int64) ([]byte, error)  { return d.device.ReadBlock(block) }
func (d *timedFlushDevice) WriteBlock(block int64, data []byte) error {
	return d.device.WriteBlock(block, data)
}
func (d *timedFlushDevice) Flush() error {
	cut := hddwritebackcache.BarrierCut{Kind: hddwritebackcache.BarrierComplete}
	if d.flushes < len(d.cuts) {
		cut = d.cuts[d.flushes]
	}
	d.flushes++
	receipt, err := d.device.FlushWithCut(cut)
	if err != nil {
		return err
	}
	if !receipt.Acknowledged {
		return errTestIO
	}
	return nil
}

func timedBase(t *testing.T) (*hddsparseblockdevice.Device, hddgeometry.Geometry, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagewalfrontierrecord.Record) {
	t.Helper()
	hg := hddgeometry.Geometry{Cylinders: 2, Surfaces: 2, SectorsPerTrack: 16}
	logical, err := hg.BlockGeometry()
	if err != nil {
		t.Fatal(err)
	}
	ceil := func(n int64) int64 { return 1 + (n-1)/logical.BytesPerBlock }
	logSize := ceil(48 + logical.BytesPerBlock)
	log := storagepagelayout.Layout{Geometry: logical, FirstBlock: 0, PageCount: 3, BlocksPerPage: logSize}
	data := storagepagelayout.Layout{Geometry: logical, FirstBlock: 3 * logSize, PageCount: 1, BlocksPerPage: 1}
	checkpoint := storagepagelayout.Layout{Geometry: logical, FirstBlock: data.FirstBlock + 1, PageCount: 2, BlocksPerPage: ceil(40)}
	frontier := storagepagelayout.Layout{Geometry: logical, FirstBlock: checkpoint.FirstBlock + checkpoint.PageCount*checkpoint.BlocksPerPage, PageCount: 4, BlocksPerPage: ceil(storagewalfrontierrecord.FrameBytes)}
	base, err := hddsparseblockdevice.New(hg)
	if err != nil {
		t.Fatal(err)
	}
	old, _ := records()
	for slot, record := range [4]storagewalfrontierrecord.Record{old, old, old, old} {
		page := recordPage(frontier, record)
		for offset := int64(0); offset < frontier.BlocksPerPage; offset++ {
			start := int(offset * logical.BytesPerBlock)
			end := start + int(logical.BytesPerBlock)
			block := frontier.FirstBlock + int64(slot)*frontier.BlocksPerPage + offset
			if err := base.WriteBlock(block, page[start:end]); err != nil {
				t.Fatal(err)
			}
		}
	}
	if err := base.Flush(); err != nil {
		t.Fatal(err)
	}
	return base, hg, log, data, checkpoint, frontier, old
}

func TestPublishCompletesFirstBankBeforeSecond(t *testing.T) {
	log, data, checkpoint, frontier := layouts(13, 64)
	old, _ := records()
	device := newDevice(frontier, [4]storagewalfrontierrecord.Record{old, old, old, old})
	_, err := Publish(device, log, data, checkpoint, frontier, old, 23)
	if err != nil {
		t.Fatal(err)
	}
	var slots []int64
	for _, block := range device.writes {
		slots = append(slots, (block-frontier.FirstBlock)/frontier.BlocksPerPage)
	}
	var runs []int64
	for _, slot := range slots {
		if len(runs) == 0 || runs[len(runs)-1] != slot {
			runs = append(runs, slot)
		}
	}
	want := []int64{0, 1, 2, 3}
	if len(runs) != len(want) {
		t.Fatalf("slot runs=%v want %v", runs, want)
	}
	for i := range want {
		if runs[i] != want[i] {
			t.Fatalf("slot runs=%v want %v", runs, want)
		}
	}
}

func TestPublishOnlyConfirmsAfterFourthBarrier(t *testing.T) {
	log, data, checkpoint, frontier := layouts(8, 64)
	old, _ := records()
	device := newDevice(frontier, [4]storagewalfrontierrecord.Record{old, old, old, old})
	device.failFlush = 4
	got, err := Publish(device, log, data, checkpoint, frontier, old, 23)
	want := Report{Observed: storagewalfrontierbankselection.Selection{Record: old, Bank: 0, Matching: [4]bool{true, true, true, true}}, Proposed: storagewalfrontierrecord.Record{Epoch: 7, Generation: 6, LastCommitLSN: 23}, Attempted: true, LastSlot: 3, WrittenBlocks: frontier.BlocksPerPage, ConfirmedCopies: 3}
	if err != errTestIO || got != want {
		t.Fatalf("last-barrier failure=(%+v,%v), want %+v", got, err, want)
	}
}

func TestEveryPhysicalPublishCutKeepsOldOrNewBank(t *testing.T) {
	proposed := storagewalfrontierrecord.Record{Epoch: 7, Generation: 6, LastCommitLSN: 23}
	for slot := int64(0); slot < 4; slot++ {
		cuts := []hddwritebackcache.BarrierCut{{Kind: hddwritebackcache.BeforeFirstSector}, {Kind: hddwritebackcache.AfterAllMedia}}
		for sector := int64(0); sector < 6; sector++ {
			cuts = append(cuts, hddwritebackcache.BarrierCut{Kind: hddwritebackcache.AtSector, SectorIndex: sector, MediaCut: hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.BeforeMediaWrite}})
			for prefix := 1; prefix < hddwritecrashcuts.BytesPerSector; prefix++ {
				prefixBytes := prefix
				cuts = append(cuts, hddwritebackcache.BarrierCut{Kind: hddwritebackcache.AtSector, SectorIndex: sector, MediaCut: hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.DuringMediaWrite, WrittenPrefix: &prefixBytes}})
			}
			cuts = append(cuts, hddwritebackcache.BarrierCut{Kind: hddwritebackcache.AtSector, SectorIndex: sector, MediaCut: hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.AfterMediaWriteBeforeResponse}})
		}
		for _, cut := range cuts {
			t.Run("slot", func(t *testing.T) {
				base, _, log, data, checkpoint, frontier, prior := timedBase(t)
				// All earlier slots acknowledge; this cut terminates this exact page barrier.
				sequence := make([]hddwritebackcache.BarrierCut, slot)
				for i := range sequence {
					sequence[i] = hddwritebackcache.BarrierCut{Kind: hddwritebackcache.BarrierComplete}
				}
				sequence = append(sequence, cut)
				device := &timedFlushDevice{device: base, cuts: sequence}
				report, err := Publish(device, log, data, checkpoint, frontier, prior, 23)
				if err != errTestIO || report.Published {
					t.Fatalf("cut slot %d=%+v, %v", slot, report, err)
				}
				restarted, err := base.Restart()
				if err != nil {
					t.Fatal(err)
				}
				selected, err := storagewalfrontiercapture.CaptureBank(restarted, log, data, checkpoint, frontier, prior.Epoch)
				if err != nil {
					t.Fatalf("cut slot %d left no selectable bank: %v", slot, err)
				}
				if selected.Record != prior && selected.Record != proposed {
					t.Fatalf("cut slot %d selected %+v, prior=%+v next=%+v", slot, selected.Record, prior, proposed)
				}
				if selected.Record != proposed && slot >= 2 {
					t.Fatalf("first bank was durable but selected old rank at slot %d", slot)
				}
			})
		}
	}
}

func FuzzPublishPreflight(f *testing.F) {
	for _, seed := range []uint64{0, 1, 2, 19, 20, 21, maxPortable, maxPortable + 1} {
		f.Add(byte(0), seed)
	}
	f.Fuzz(func(t *testing.T, selector byte, rank uint64) {
		log, data, checkpoint, frontier := layouts(8, 64)
		old, _ := records()
		recordsAt := [4]storagewalfrontierrecord.Record{old, old, old, old}
		expected := old
		if selector&1 != 0 {
			expected.LastCommitLSN++
		}
		device := newDevice(frontier, recordsAt)
		got, err := Publish(device, log, data, checkpoint, frontier, expected, rank)
		if selector&1 != 0 {
			if got != (Report{}) || err != ErrFrontierChanged || len(device.writes) != 0 || device.flushes != 0 {
				t.Fatalf("stale expected=(%+v,%v)", got, err)
			}
			return
		}
		valid := rank > old.LastCommitLSN && rank <= maxPortable
		if !valid {
			if got != (Report{}) || err != ErrCommitLSN || len(device.writes) != 0 || device.flushes != 0 {
				t.Fatalf("rank %d=(%+v,%v)", rank, got, err)
			}
			return
		}
		if err != nil || !got.Published || got.Proposed.LastCommitLSN != rank || got.ConfirmedCopies != 4 {
			t.Fatalf("valid rank %d=(%+v,%v)", rank, got, err)
		}
	})
}
