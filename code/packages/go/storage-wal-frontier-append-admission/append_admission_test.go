package storagewalfrontierappendadmission

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalfrontieradmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-admission"
	storagewalfrontierbankpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-publication"
	storagewalfrontierclear "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-clear"
	storagewalfrontierprefix "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
)

var errDeviceRead = errors.New("injected block read failure")

type tracedDevice struct {
	geometry   blockdevicecontract.Geometry
	blocks     map[int64][]byte
	reads      []int64
	readErrors map[int64]error
	shortBlock int64
	writes     int
	flushes    int
}

type geometryFlipDevice struct {
	*tracedDevice
	calls int
}

func (device *tracedDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }
func (device *geometryFlipDevice) Geometry() blockdevicecontract.Geometry {
	device.calls++
	if device.calls == 4 {
		geometry := device.geometry
		geometry.BlockCount++
		return geometry
	}
	return device.geometry
}
func (device *tracedDevice) ReadBlock(block int64) ([]byte, error) {
	device.reads = append(device.reads, block)
	if err := device.readErrors[block]; err != nil {
		return nil, err
	}
	value := bytes.Clone(device.blocks[block])
	if block == device.shortBlock {
		return value[:len(value)-1], nil
	}
	return value, nil
}
func (device *tracedDevice) WriteBlock(block int64, data []byte) error {
	device.writes++
	device.blocks[block] = bytes.Clone(data)
	return nil
}
func (device *tracedDevice) Flush() error { device.flushes++; return nil }

type suffixKind uint8

const (
	suffixZero suffixKind = iota
	suffixValidTransaction
	suffixMalformed
	suffixSingleByte
)

func testLayouts() (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	geometry := blockdevicecontract.Geometry{BlockCount: 256, BytesPerBlock: 8}
	return storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 8, BlocksPerPage: 24},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 192, PageCount: 1, BlocksPerPage: 16},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 208, PageCount: 2, BlocksPerPage: 5},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 218, PageCount: 4, BlocksPerPage: 6}
}

func storePage(device *tracedDevice, layout storagepagelayout.Layout, pageID int64, page []byte) {
	span, err := layout.Span(pageID)
	if err != nil {
		panic(err)
	}
	width := int(layout.Geometry.BytesPerBlock)
	for offset := int64(0); offset < span.BlockCount; offset++ {
		start := int(offset) * width
		device.blocks[span.FirstBlock+offset] = bytes.Clone(page[start : start+width])
	}
}

func encodeWALPage(t *testing.T, log storagepagelayout.Layout, record storagewalrecord.Record) []byte {
	t.Helper()
	page, err := storagewalpageslot.EncodePage(log.BlocksPerPage*log.Geometry.BytesPerBlock, record)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func encodeFrontier(t *testing.T, frontier storagepagelayout.Layout, record storagewalfrontierrecord.Record) []byte {
	t.Helper()
	frame, err := storagewalfrontierrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	page := make([]byte, int(frontier.BlocksPerPage*frontier.Geometry.BytesPerBlock))
	copy(page, frame)
	return page
}

func makeDevice(t *testing.T, rank int64, suffix suffixKind, dissent bool) (*tracedDevice, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	t.Helper()
	log, data, checkpoint, frontier := testLayouts()
	device := &tracedDevice{
		geometry: log.Geometry, blocks: make(map[int64][]byte), readErrors: make(map[int64]error), shortBlock: -1,
	}
	for block := int64(0); block < log.Geometry.BlockCount; block++ {
		device.blocks[block] = make([]byte, int(log.Geometry.BytesPerBlock))
	}
	checkpointRecords := [2]storagewalcheckpointrecord.Record{
		{Phase: storagewalcheckpointrecord.Ready, Epoch: 6, PreviousLSN: 90},
		{Phase: storagewalcheckpointrecord.Ready, Epoch: 7, PreviousLSN: 9_007_199_254_740_991},
	}
	for slot, record := range checkpointRecords {
		page, err := storagewalcheckpointslot.Stage(record)
		if err != nil {
			t.Fatal(err)
		}
		page[storagewalcheckpointslot.GuardOffset] = 0
		storePage(device, checkpoint, int64(slot), page)
	}
	frontierRecord := storagewalfrontierrecord.Record{Epoch: 7, Generation: 3, LastCommitLSN: uint64(rank)}
	if rank == 0 {
		frontierRecord = storagewalfrontierrecord.Record{Epoch: 7, Generation: 1}
	}
	frontierPage := encodeFrontier(t, frontier, frontierRecord)
	for slot := int64(0); slot < frontier.PageCount; slot++ {
		storePage(device, frontier, slot, frontierPage)
	}
	if dissent {
		older := encodeFrontier(t, frontier, storagewalfrontierrecord.Record{Epoch: 7, Generation: 2, LastCommitLSN: 2})
		storePage(device, frontier, 0, older)
	}
	if rank > 0 {
		records := []storagewalrecord.Record{
			{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 7},
			{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 7, PageID: 0, Image: bytes.Repeat([]byte{0x4b}, int(data.BlocksPerPage*data.Geometry.BytesPerBlock))},
			{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 7},
		}
		if rank == log.PageCount {
			records = []storagewalrecord.Record{{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 7}}
			for lsn := int64(2); lsn < log.PageCount; lsn++ {
				records = append(records, storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: uint64(lsn), TxID: 7, PageID: 0, Image: bytes.Repeat([]byte{byte(lsn)}, int(data.BlocksPerPage*data.Geometry.BytesPerBlock))})
			}
			records = append(records, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: uint64(log.PageCount), TxID: 7})
		}
		for index, record := range records {
			storePage(device, log, int64(index), encodeWALPage(t, log, record))
		}
	}
	suffixPage := int64(rank)
	switch suffix {
	case suffixValidTransaction:
		for index, record := range []storagewalrecord.Record{
			{Kind: storagewalrecord.BeginTransaction, LSN: uint64(suffixPage + 1), TxID: 99},
			{Kind: storagewalrecord.CommitTransaction, LSN: uint64(suffixPage + 2), TxID: 99},
		} {
			storePage(device, log, suffixPage+int64(index), encodeWALPage(t, log, record))
		}
	case suffixMalformed:
		page := make([]byte, int(log.BlocksPerPage*log.Geometry.BytesPerBlock))
		page[0] = 1
		storePage(device, log, suffixPage, page)
	case suffixSingleByte:
		page := make([]byte, int(log.BlocksPerPage*log.Geometry.BytesPerBlock))
		page[len(page)-1] = 0x80
		storePage(device, log, suffixPage, page)
	}
	return device, log, data, checkpoint, frontier
}

func suffixFirstBlock(log storagepagelayout.Layout, rank int64) int64 {
	return log.FirstBlock + rank*log.BlocksPerPage
}

func pageBytesForTest(device *tracedDevice, layout storagepagelayout.Layout, pageID int64) []byte {
	result := make([]byte, int(layout.BlocksPerPage*layout.Geometry.BytesPerBlock))
	for block := int64(0); block < layout.BlocksPerPage; block++ {
		copy(result[int(block*layout.Geometry.BytesPerBlock):], device.blocks[layout.FirstBlock+pageID*layout.BlocksPerPage+block])
	}
	return result
}

func TestCaptureAllowsZeroSuffixAndReturnsExactDetachedAdmission(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, 3, suffixZero, false)
	want, err := storagewalfrontieradmission.Capture(device, log, data, checkpoint, frontier)
	if err != nil {
		t.Fatal(err)
	}
	device.reads = nil
	got, err := Capture(device, log, data, checkpoint, frontier)
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("Capture=(%+v,%v), admission=%+v", got, err, want)
	}
	if device.writes != 0 || device.flushes != 0 {
		t.Fatalf("effects writes=%d flushes=%d", device.writes, device.flushes)
	}
	wantReads := make([]int64, 0, checkpoint.PageCount*checkpoint.BlocksPerPage+frontier.PageCount*frontier.BlocksPerPage+log.PageCount*log.BlocksPerPage)
	for block := checkpoint.FirstBlock; block < checkpoint.FirstBlock+checkpoint.PageCount*checkpoint.BlocksPerPage; block++ {
		wantReads = append(wantReads, block)
	}
	for block := frontier.FirstBlock; block < frontier.FirstBlock+frontier.PageCount*frontier.BlocksPerPage; block++ {
		wantReads = append(wantReads, block)
	}
	for block := log.FirstBlock; block < log.FirstBlock+log.PageCount*log.BlocksPerPage; block++ {
		wantReads = append(wantReads, block)
	}
	if !reflect.DeepEqual(device.reads, wantReads) {
		t.Fatalf("ordered admission+sufix reads=%v want %v", device.reads, wantReads)
	}
	if len(device.reads) == 0 {
		t.Fatal("successful capture read no authority")
	}
	wantSuffixReads := make([]int64, 0, (log.PageCount-3)*log.BlocksPerPage)
	for page := int64(3); page < log.PageCount; page++ {
		for block := int64(0); block < log.BlocksPerPage; block++ {
			wantSuffixReads = append(wantSuffixReads, page*log.BlocksPerPage+block)
		}
	}
	if !reflect.DeepEqual(device.reads[len(device.reads)-len(wantSuffixReads):], wantSuffixReads) {
		t.Fatalf("suffix reads=%v want %v", device.reads[len(device.reads)-len(wantSuffixReads):], wantSuffixReads)
	}
	got.Writes[0].Record.Image[0] ^= 0xff
	if want.Writes[0].Record.Image[0] != 0x4b {
		t.Fatal("returned plan aliases the previously admitted snapshot")
	}
}

func TestCaptureRejectsCompleteUnauthorizedSuffixTransaction(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, 3, suffixValidTransaction, false)
	got, err := Capture(device, log, data, checkpoint, frontier)
	var slot storagewalfrontierprefix.SlotError
	if !reflect.DeepEqual(got, storagewalfrontieradmission.Snapshot{}) || !errors.As(err, &slot) || slot.Page != 3 || slot.Cause != ErrUnclearedSuffix {
		t.Fatalf("unauthorized transaction=(%+v,%#v)", got, err)
	}
	if device.writes != 0 || device.flushes != 0 || len(device.reads) != 10+24+72+24 {
		t.Fatalf("read/effects lengths reads=%d writes=%d flushes=%d", len(device.reads), device.writes, device.flushes)
	}
}

func TestCaptureAdmitsAfterRecoveryClearsTheSameFrontierSuffix(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, 3, suffixValidTransaction, false)
	if snapshot, err := Capture(device, log, data, checkpoint, frontier); !reflect.DeepEqual(snapshot, storagewalfrontieradmission.Snapshot{}) || err == nil {
		t.Fatalf("dirty suffix was admitted: snapshot=%+v err=%v", snapshot, err)
	}
	receipt, err := storagewalfrontierclear.ClearSuffix(device, log, data, 3)
	if err != nil || !receipt.Acknowledged {
		t.Fatalf("ClearSuffix=(%+v,%v)", receipt, err)
	}
	device.reads = nil
	snapshot, err := Capture(device, log, data, checkpoint, frontier)
	if err != nil || snapshot.Frontier.Record.LastCommitLSN != 3 || len(snapshot.Writes) != 1 {
		t.Fatalf("recovered suffix=(%+v,%v)", snapshot, err)
	}
	for _, value := range pageBytesForTest(device, log, 3) {
		if value != 0 {
			t.Fatal("recovery left nonzero suffix bytes")
		}
	}
}

func TestCaptureRejectsRawMalformedAndLateDirtySuffixPages(t *testing.T) {
	for _, test := range []struct {
		name   string
		suffix suffixKind
		page   int64
	}{
		{name: "malformed-first", suffix: suffixMalformed, page: 3},
		{name: "last-byte-first", suffix: suffixSingleByte, page: 3},
	} {
		t.Run(test.name, func(t *testing.T) {
			device, log, data, checkpoint, frontier := makeDevice(t, 3, test.suffix, false)
			got, err := Capture(device, log, data, checkpoint, frontier)
			var slot storagewalfrontierprefix.SlotError
			if !reflect.DeepEqual(got, storagewalfrontieradmission.Snapshot{}) || !errors.As(err, &slot) || slot.Page != test.page || slot.Cause != ErrUnclearedSuffix {
				t.Fatalf("Capture=(%+v,%#v)", got, err)
			}
			if device.writes != 0 || device.flushes != 0 || len(device.reads) != 10+24+72+24 {
				t.Fatalf("reads=%d writes=%d flushes=%d", len(device.reads), device.writes, device.flushes)
			}
		})
	}
	device, log, data, checkpoint, frontier := makeDevice(t, 3, suffixZero, false)
	device.blocks[suffixFirstBlock(log, 5)+log.BlocksPerPage-1][7] = 0x77
	got, err := Capture(device, log, data, checkpoint, frontier)
	var slot storagewalfrontierprefix.SlotError
	if !reflect.DeepEqual(got, storagewalfrontieradmission.Snapshot{}) || !errors.As(err, &slot) || slot.Page != 5 || slot.Cause != ErrUnclearedSuffix {
		t.Fatalf("late dirty suffix=(%+v,%#v)", got, err)
	}
	if len(device.reads) != 10+24+72+3*24 || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("did not stop at first dirty page: reads=%d writes=%d flushes=%d", len(device.reads), device.writes, device.flushes)
	}
}

func TestCaptureRequiresUnreconciledBanksBeforeSuffixRead(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, 3, suffixValidTransaction, true)
	got, err := Capture(device, log, data, checkpoint, frontier)
	if !reflect.DeepEqual(got, storagewalfrontieradmission.Snapshot{}) || err != storagewalfrontierbankpublication.ErrReconcileRequired {
		t.Fatalf("dissenting copies=(%+v,%v)", got, err)
	}
	if len(device.reads) != 10+24+72 || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("suffix read before reconcile: reads=%d writes=%d flushes=%d", len(device.reads), device.writes, device.flushes)
	}
}

func TestCapturePreservesProtectedAdmissionFailureBeforeSuffix(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, 3, suffixZero, false)
	storePage(device, log, 2, make([]byte, int(log.BlocksPerPage*log.Geometry.BytesPerBlock)))
	got, err := Capture(device, log, data, checkpoint, frontier)
	var slot storagewalfrontierprefix.SlotError
	if !reflect.DeepEqual(got, storagewalfrontieradmission.Snapshot{}) || !errors.As(err, &slot) || slot.Page != 2 || slot.Cause != storagewalfrontierprefix.ErrMissingRecord {
		t.Fatalf("protected prefix refusal=(%+v,%#v)", got, err)
	}
	if len(device.reads) != 10+24+3*24 || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("suffix read after protected refusal: reads=%d writes=%d flushes=%d", len(device.reads), device.writes, device.flushes)
	}
}

func TestCaptureForwardsPagerOpenErrorAfterAdmission(t *testing.T) {
	base, log, data, checkpoint, frontier := makeDevice(t, 3, suffixZero, false)
	device := &geometryFlipDevice{tracedDevice: base}
	got, err := Capture(device, log, data, checkpoint, frontier)
	if !reflect.DeepEqual(got, storagewalfrontieradmission.Snapshot{}) || err != storagepageio.ErrGeometryMismatch || device.calls != 4 {
		t.Fatalf("pager-open refusal=(%+v,%v), geometry calls=%d", got, err, device.calls)
	}
	if len(base.reads) != 10+24+3*24 || base.writes != 0 || base.flushes != 0 {
		t.Fatalf("suffix read after pager-open refusal: reads=%d writes=%d flushes=%d", len(base.reads), base.writes, base.flushes)
	}
}

func TestCaptureWrapsSuffixReadAndWidthFailuresAtExactPage(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, 3, suffixZero, false)
	first := suffixFirstBlock(log, 3)
	device.readErrors[first+5] = errDeviceRead
	got, err := Capture(device, log, data, checkpoint, frontier)
	var slot storagewalfrontierprefix.SlotError
	if !reflect.DeepEqual(got, storagewalfrontieradmission.Snapshot{}) || !errors.As(err, &slot) || slot.Page != 3 || !errors.Is(err, errDeviceRead) {
		t.Fatalf("read refusal=(%+v,%#v)", got, err)
	}
	if len(device.reads) != 10+24+72+6 || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("read refusal trace=%v", device.reads)
	}

	device, log, data, checkpoint, frontier = makeDevice(t, 3, suffixZero, false)
	device.shortBlock = first + 5
	got, err = Capture(device, log, data, checkpoint, frontier)
	if !reflect.DeepEqual(got, storagewalfrontieradmission.Snapshot{}) || !errors.As(err, &slot) || slot.Page != 3 || slot.Cause != storagepageio.ErrBlockWidthMismatch {
		t.Fatalf("short block=(%+v,%#v)", got, err)
	}
	if len(device.reads) != 10+24+72+6 || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("short block trace length=%d", len(device.reads))
	}
}

func TestCaptureFullReservationHasNoSuffixReads(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, 8, suffixZero, false)
	got, err := Capture(device, log, data, checkpoint, frontier)
	if err != nil || got.Frontier.Record.LastCommitLSN != 8 || len(got.Writes) != 6 {
		t.Fatalf("full reservation=(%+v,%v)", got, err)
	}
	if len(device.reads) != 10+24+8*24 || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("full reservation read/effects=%d/%d/%d", len(device.reads), device.writes, device.flushes)
	}
}

func FuzzCaptureRejectsDirtySuffix(f *testing.F) {
	f.Add(uint8(0), uint8(0), uint8(0))
	f.Add(uint8(1), uint8(3), uint8(0x80))
	f.Add(uint8(2), uint8(7), uint8(1))
	f.Add(uint8(3), uint8(4), uint8(0))
	f.Fuzz(func(t *testing.T, mode, pageChoice, dirty byte) {
		device, log, data, checkpoint, frontier := makeDevice(t, 3, suffixZero, false)
		page := int64(3 + pageChoice%5)
		if mode&1 != 0 {
			device.blocks[suffixFirstBlock(log, page)][int(mode)%8] = dirty | 1
		}
		if mode&2 != 0 {
			device.readErrors[suffixFirstBlock(log, page)] = errDeviceRead
		}
		got, err := Capture(device, log, data, checkpoint, frontier)
		if device.writes != 0 || device.flushes != 0 {
			t.Fatal("Capture caused a device effect")
		}
		if err == nil {
			if mode&3 != 0 || !reflect.DeepEqual(got.Frontier.Record, storagewalfrontierrecord.Record{Epoch: 7, Generation: 3, LastCommitLSN: 3}) || len(got.Writes) != 1 {
				t.Fatalf("unexpected admission mode=%d snapshot=%+v", mode, got)
			}
			return
		}
		if !reflect.DeepEqual(got, storagewalfrontieradmission.Snapshot{}) {
			t.Fatalf("refusal returned snapshot: %+v", got)
		}
		var slot storagewalfrontierprefix.SlotError
		if errors.As(err, &slot) && slot.Page < 3 {
			t.Fatalf("suffix refusal points into protected prefix: %+v", slot)
		}
	})
}
