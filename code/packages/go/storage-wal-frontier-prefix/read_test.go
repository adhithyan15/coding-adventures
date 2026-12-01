package storagewalfrontierprefix

import (
	"bytes"
	"errors"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddsparseblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewaldatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
)

var errReadTest = errors.New("test read refusal")

type tracedDevice struct {
	geometry   blockdevicecontract.Geometry
	blocks     map[int64][]byte
	reads      []int64
	readErrors map[int64]error
	shortBlock int64
	writes     int
	flushes    int
}

func (d *tracedDevice) Geometry() blockdevicecontract.Geometry { return d.geometry }
func (d *tracedDevice) ReadBlock(block int64) ([]byte, error) {
	d.reads = append(d.reads, block)
	if err := d.readErrors[block]; err != nil {
		return nil, err
	}
	value := bytes.Clone(d.blocks[block])
	if block == d.shortBlock {
		return value[:len(value)-1], nil
	}
	return value, nil
}
func (d *tracedDevice) WriteBlock(int64, []byte) error { d.writes++; return nil }
func (d *tracedDevice) Flush() error                   { d.flushes++; return nil }

func testLayouts() (storagepagelayout.Layout, storagepagelayout.Layout) {
	g := blockdevicecontract.Geometry{BlockCount: 64, BytesPerBlock: 8}
	return storagepagelayout.Layout{Geometry: g, FirstBlock: 0, PageCount: 4, BlocksPerPage: 8}, storagepagelayout.Layout{Geometry: g, FirstBlock: 32, PageCount: 1, BlocksPerPage: 2}
}

func validRecords() []storagewalrecord.Record {
	return []storagewalrecord.Record{
		{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 7},
		{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 7, PageID: 4, Image: []byte("owned-page-image")},
		{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 7},
	}
}

func encodedPage(t *testing.T, record storagewalrecord.Record) []byte {
	t.Helper()
	page, err := storagewalpageslot.EncodePage(64, record)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func newTraced(t *testing.T, log storagepagelayout.Layout, records []storagewalrecord.Record) *tracedDevice {
	t.Helper()
	d := &tracedDevice{geometry: log.Geometry, blocks: make(map[int64][]byte), readErrors: make(map[int64]error), shortBlock: -1}
	for pageID, record := range records {
		page := encodedPage(t, record)
		for offset := int64(0); offset < log.BlocksPerPage; offset++ {
			start := int(offset * log.Geometry.BytesPerBlock)
			end := start + int(log.Geometry.BytesPerBlock)
			d.blocks[int64(pageID)*log.BlocksPerPage+offset] = bytes.Clone(page[start:end])
		}
	}
	return d
}

func TestReadCommittedPrefixAndStopsAtFrontier(t *testing.T) {
	log, data := testLayouts()
	source := validRecords()
	device := newTraced(t, log, append(source, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 4, TxID: 8}))
	// A malformed suffix is intentionally outside the admitted physical bound.
	device.blocks[3*log.BlocksPerPage][0] = 1
	got, err := Read(device, log, data, 3)
	if err != nil || len(got) != 3 || got[2].Kind != storagewalrecord.CommitTransaction {
		t.Fatalf("Read=(%+v,%v)", got, err)
	}
	if !bytes.Equal(got[1].Image, source[1].Image) {
		t.Fatalf("image=%q", got[1].Image)
	}
	wantReads := make([]int64, 0, 3*int(log.BlocksPerPage))
	for page := int64(0); page < 3; page++ {
		for offset := int64(0); offset < log.BlocksPerPage; offset++ {
			wantReads = append(wantReads, page*log.BlocksPerPage+offset)
		}
	}
	if !equalBlocks(device.reads, wantReads) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("reads=%v writes=%d flushes=%d", device.reads, device.writes, device.flushes)
	}
	device.blocks[log.BlocksPerPage+6][0] ^= 0xff
	if !bytes.Equal(got[1].Image, source[1].Image) {
		t.Fatal("returned image aliases device bytes")
	}
}

func TestReadZeroRankAndRankBoundaries(t *testing.T) {
	log, data := testLayouts()
	device := newTraced(t, log, validRecords())
	got, err := Read(device, log, data, 0)
	if err != nil || got != nil || len(device.reads) != 0 {
		t.Fatalf("zero=(%v,%v), reads=%v", got, err, device.reads)
	}
	wrongGeometry := newTraced(t, log, validRecords())
	wrongGeometry.geometry.BlockCount++
	if got, err := Read(wrongGeometry, log, data, 0); got != nil || err != storagepageio.ErrGeometryMismatch || len(wrongGeometry.reads) != 0 {
		t.Fatalf("zero rank must still open pager=(%v,%v)", got, err)
	}
	for _, rank := range []uint64{1, 5, ^uint64(0)} {
		got, err := Read(device, log, data, rank)
		if got != nil || err != ErrFrontierRank || len(device.reads) != 0 {
			t.Fatalf("rank %d=(%v,%v), reads=%v", rank, got, err, device.reads)
		}
	}
	// Rank two is in range but must end at Commit; it must not read page two.
	got, err = Read(device, log, data, 2)
	var slot SlotError
	if got != nil || !errors.As(err, &slot) || slot.Page != 1 || slot.Cause != ErrCommitAnchor || len(device.reads) != 2*int(log.BlocksPerPage) {
		t.Fatalf("rank two=(%v,%v), reads=%v", got, err, device.reads)
	}
}

func TestReadRequiresCommitAtLastBeginOrPageImage(t *testing.T) {
	log, data := testLayouts()
	for _, terminal := range []storagewalrecord.Record{
		{Kind: storagewalrecord.BeginTransaction, LSN: 3, TxID: 7},
		{Kind: storagewalrecord.WritePageImage, LSN: 3, TxID: 7, PageID: 4, Image: []byte("next")},
	} {
		records := validRecords()
		records[2] = terminal
		device := newTraced(t, log, records)
		got, err := Read(device, log, data, 3)
		var slot SlotError
		if got != nil || !errors.As(err, &slot) || slot.Page != 2 || !errors.Is(err, ErrCommitAnchor) {
			t.Fatalf("terminal kind %d=(%v,%v)", terminal.Kind, got, err)
		}
	}
}

func TestReadWrapsExactReadAndDecodeRefusals(t *testing.T) {
	log, data := testLayouts()
	records := validRecords()
	t.Run("block read", func(t *testing.T) {
		device := newTraced(t, log, records)
		failed := log.BlocksPerPage + 2
		device.readErrors[failed] = errReadTest
		got, err := Read(device, log, data, 3)
		var slot SlotError
		if got != nil || !errors.As(err, &slot) || slot.Page != 1 || !errors.Is(err, errReadTest) || len(device.reads) != int(failed+1) {
			t.Fatalf("read=(%v,%v) blocks=%v", got, err, device.reads)
		}
	})
	t.Run("short width", func(t *testing.T) {
		device := newTraced(t, log, records)
		device.shortBlock = 2
		got, err := Read(device, log, data, 3)
		var slot SlotError
		if got != nil || !errors.As(err, &slot) || slot.Page != 0 || !errors.Is(err, storagepageio.ErrBlockWidthMismatch) {
			t.Fatalf("short=(%v,%v)", got, err)
		}
	})
	t.Run("vacant", func(t *testing.T) {
		device := newTraced(t, log, records)
		for off := int64(0); off < log.BlocksPerPage; off++ {
			device.blocks[log.BlocksPerPage+off] = make([]byte, 8)
		}
		got, err := Read(device, log, data, 3)
		var slot SlotError
		if got != nil || !errors.As(err, &slot) || slot.Page != 1 || !errors.Is(err, ErrMissingRecord) {
			t.Fatalf("vacant=(%v,%v)", got, err)
		}
	})
	t.Run("damaged", func(t *testing.T) {
		device := newTraced(t, log, records)
		device.blocks[2][0] ^= 0xff
		got, err := Read(device, log, data, 3)
		var slot SlotError
		if got != nil || !errors.As(err, &slot) || slot.Page != 0 || errors.Is(err, ErrMissingRecord) {
			t.Fatalf("damaged=(%v,%v)", got, err)
		}
	})
	t.Run("sequence", func(t *testing.T) {
		device := newTraced(t, log, records)
		wrong := records[1]
		wrong.LSN = 4
		page := encodedPage(t, wrong)
		for off := int64(0); off < log.BlocksPerPage; off++ {
			start := int(off * 8)
			device.blocks[log.BlocksPerPage+off] = bytes.Clone(page[start : start+8])
		}
		got, err := Read(device, log, data, 3)
		var slot SlotError
		if got != nil || !errors.As(err, &slot) || slot.Page != 1 || !errors.Is(err, storagewalscan.ErrSequence) {
			t.Fatalf("sequence=(%v,%v)", got, err)
		}
	})
}

func TestReadLayoutAndRankErrorOrder(t *testing.T) {
	log, data := testLayouts()
	device := newTraced(t, log, validRecords())
	badLog := log
	badLog.PageCount = 2
	if got, err := Read(device, badLog, data, 1); got != nil || err != storagewaldatalayout.ErrLogTooSmall || len(device.reads) != 0 {
		t.Fatalf("layout before rank=(%v,%v)", got, err)
	}
	badData := data
	badData.FirstBlock = log.FirstBlock + 1
	if got, err := Read(device, log, badData, 1); got != nil || err != storagewaldatalayout.ErrLayoutOverlap || len(device.reads) != 0 {
		t.Fatalf("layout overlap before rank=(%v,%v)", got, err)
	}
}

func TestReadValidPrefixAfterDurableRestart(t *testing.T) {
	hg := hddgeometry.Geometry{Cylinders: 4, Surfaces: 1, SectorsPerTrack: 16}
	geometry, err := hg.BlockGeometry()
	if err != nil {
		t.Fatal(err)
	}
	log := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 4, BlocksPerPage: 8}
	data := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 32, PageCount: 1, BlocksPerPage: 2}
	device, err := hddsparseblockdevice.New(hg)
	if err != nil {
		t.Fatal(err)
	}
	for pageID, record := range validRecords() {
		page := encodedPage(t, record)
		for offset := int64(0); offset < log.BlocksPerPage; offset++ {
			start := int(offset * geometry.BytesPerBlock)
			if err := device.WriteBlock(int64(pageID)*log.BlocksPerPage+offset, page[start:start+int(geometry.BytesPerBlock)]); err != nil {
				t.Fatal(err)
			}
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	badTail := make([]byte, int(log.BlocksPerPage*geometry.BytesPerBlock))
	badTail[0] = 0xff
	for offset := int64(0); offset < log.BlocksPerPage; offset++ {
		start := int(offset * geometry.BytesPerBlock)
		if err := device.WriteBlock(3*log.BlocksPerPage+offset, badTail[start:start+int(geometry.BytesPerBlock)]); err != nil {
			t.Fatal(err)
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	restarted, err := device.Restart()
	if err != nil {
		t.Fatal(err)
	}
	got, err := Read(restarted, log, data, 3)
	if err != nil || len(got) != 3 || got[2].Kind != storagewalrecord.CommitTransaction {
		t.Fatalf("restarted read=(%+v,%v)", got, err)
	}
}

func equalBlocks(left, right []int64) bool {
	if len(left) != len(right) {
		return false
	}
	for i := range left {
		if left[i] != right[i] {
			return false
		}
	}
	return true
}

func FuzzReadStopsAtAdmittedFrontier(f *testing.F) {
	for _, rank := range []uint64{0, 1, 2, 3, 4, 5, ^uint64(0)} {
		f.Add(byte(rank), rank)
	}
	f.Fuzz(func(t *testing.T, selector byte, rank uint64) {
		log, data := testLayouts()
		records := append(validRecords(), storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 4, TxID: 7})
		device := newTraced(t, log, records)
		if selector&1 != 0 {
			device.blocks[3*log.BlocksPerPage][0] = 1
		}
		got, err := Read(device, log, data, rank)
		if rank == 0 {
			if err != nil || got != nil || len(device.reads) != 0 {
				t.Fatalf("zero=(%v,%v)", got, err)
			}
			return
		}
		if rank == 1 || rank > uint64(log.PageCount) {
			if got != nil || err != ErrFrontierRank || len(device.reads) != 0 {
				t.Fatalf("bad rank=%d got=(%v,%v) reads=%v", rank, got, err, device.reads)
			}
			return
		}
		if rank == 3 {
			if err != nil || len(got) != 3 || got[2].Kind != storagewalrecord.CommitTransaction {
				t.Fatalf("rank3=(%+v,%v)", got, err)
			}
			return
		}
		var slot SlotError
		if got != nil || !errors.As(err, &slot) || slot.Page != int64(rank-1) {
			t.Fatalf("rank %d terminal=(%+v,%v)", rank, got, err)
		}
		if rank == 2 || (rank == 4 && selector&1 == 0) {
			if !errors.Is(err, ErrCommitAnchor) {
				t.Fatalf("rank %d cause=%v, want commit anchor", rank, err)
			}
		} else if err == nil {
			t.Fatalf("rank %d accepted malformed suffix", rank)
		}
	})
}
