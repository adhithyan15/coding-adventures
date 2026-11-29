package storagewalfrontiercommit

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalfrontierappendadmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-append-admission"
	storagewalfrontierbankpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-publication"
	storagewalfrontierprefix "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalpublishcommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
	storagewalredoplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan"
)

var errWrite = errors.New("injected write failure")
var errFlush = errors.New("injected flush failure")

type testDevice struct {
	geometry   blockdevicecontract.Geometry
	blocks     map[int64][]byte
	writes     []int64
	writeAt    int
	flushAt    int
	flushes    int
	events     []string
	dataWrites int
}

func (device *testDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }
func (device *testDevice) ReadBlock(block int64) ([]byte, error) {
	return bytes.Clone(device.blocks[block]), nil
}
func (device *testDevice) WriteBlock(block int64, data []byte) error {
	index := len(device.writes)
	device.writes = append(device.writes, block)
	kind := "Wlog"
	if block >= 218 && block < 242 {
		kind = "Wfrontier"
	} else if block >= 192 && block < 208 {
		kind = "Wdata"
		device.dataWrites++
	}
	device.events = append(device.events, kind)
	if index == device.writeAt {
		return errWrite
	}
	device.blocks[block] = bytes.Clone(data)
	return nil
}
func (device *testDevice) Flush() error {
	index := device.flushes
	device.flushes++
	device.events = append(device.events, "F")
	if index == device.flushAt {
		return errFlush
	}
	return nil
}

func testLayouts() (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	geometry := blockdevicecontract.Geometry{BlockCount: 256, BytesPerBlock: 8}
	return storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 8, BlocksPerPage: 24},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 192, PageCount: 1, BlocksPerPage: 16},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 208, PageCount: 2, BlocksPerPage: 5},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 218, PageCount: 4, BlocksPerPage: 6}
}

func storePage(device *testDevice, layout storagepagelayout.Layout, pageID int64, page []byte) {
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

func makeDevice(t *testing.T, checkpointEpoch, generation uint64, dirtySuffix bool) (*testDevice, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, []byte) {
	t.Helper()
	log, data, checkpoint, frontier := testLayouts()
	device := &testDevice{geometry: log.Geometry, blocks: make(map[int64][]byte), writeAt: -1, flushAt: -1}
	for block := int64(0); block < log.Geometry.BlockCount; block++ {
		device.blocks[block] = make([]byte, int(log.Geometry.BytesPerBlock))
	}
	for slot, record := range [2]storagewalcheckpointrecord.Record{
		{Phase: storagewalcheckpointrecord.Ready, Epoch: checkpointEpoch - 1, PreviousLSN: 90},
		{Phase: storagewalcheckpointrecord.Ready, Epoch: checkpointEpoch, PreviousLSN: 3},
	} {
		page, err := storagewalcheckpointslot.Stage(record)
		if err != nil {
			t.Fatal(err)
		}
		page[storagewalcheckpointslot.GuardOffset] = 0
		storePage(device, checkpoint, int64(slot), page)
	}
	frontierRecord := storagewalfrontierrecord.Record{Epoch: checkpointEpoch, Generation: generation, LastCommitLSN: 3}
	frame, err := storagewalfrontierrecord.Encode(frontierRecord)
	if err != nil {
		t.Fatal(err)
	}
	frontierPage := make([]byte, int(frontier.BlocksPerPage*frontier.Geometry.BytesPerBlock))
	copy(frontierPage, frame)
	for slot := int64(0); slot < frontier.PageCount; slot++ {
		storePage(device, frontier, slot, frontierPage)
	}
	image := bytes.Repeat([]byte{0x5a}, int(data.BlocksPerPage*data.Geometry.BytesPerBlock))
	records := []storagewalrecord.Record{
		{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 11},
		{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 11, PageID: 0, Image: image},
		{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 11},
	}
	for index, record := range records {
		page, err := storagewalpageslot.EncodePage(log.BlocksPerPage*log.Geometry.BytesPerBlock, record)
		if err != nil {
			t.Fatal(err)
		}
		storePage(device, log, int64(index), page)
	}
	if dirtySuffix {
		page, err := storagewalpageslot.EncodePage(log.BlocksPerPage*log.Geometry.BytesPerBlock, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 4, TxID: 99})
		if err != nil {
			t.Fatal(err)
		}
		storePage(device, log, 3, page)
	}
	return device, log, data, checkpoint, frontier, image
}

func imageRequest(data storagepagelayout.Layout, image []byte) []storagewalpreparecommit.PageImage {
	return []storagewalpreparecommit.PageImage{{PageID: 0, Image: bytes.Clone(image)}}
}

func expectedEvents() []string {
	var events []string
	for record := 0; record < 3; record++ {
		for block := 0; block < 24; block++ {
			events = append(events, "Wlog")
		}
		events = append(events, "F")
	}
	for slot := 0; slot < 4; slot++ {
		for block := 0; block < 6; block++ {
			events = append(events, "Wfrontier")
		}
		events = append(events, "F")
	}
	for block := 0; block < 16; block++ {
		events = append(events, "Wdata")
	}
	events = append(events, "F")
	return events
}

func TestCommitPublishesWALThenAllFrontiersThenData(t *testing.T) {
	device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 3, false)
	result, err := Commit(device, log, data, checkpoint, frontier, 7, 22, imageRequest(data, image))
	if err != nil || !result.Applied {
		t.Fatalf("Commit=(%+v,%v)", result, err)
	}
	if result.Before.Checkpoint.Record.Epoch != 7 || result.Before.Frontier.Record.LastCommitLSN != 3 || result.Log.AcknowledgedRecords != 3 || result.Log.LastLSN != 6 || len(result.Log.Committed) != 3 {
		t.Fatalf("before/log=%+v/%+v", result.Before, result.Log)
	}
	if !result.Frontier.Published || result.Frontier.ConfirmedCopies != 4 || result.Frontier.Proposed.Generation != 4 || result.Frontier.Proposed.LastCommitLSN != result.Log.LastLSN {
		t.Fatalf("frontier=%+v", result.Frontier)
	}
	if result.Data.AcknowledgedWrites != 1 || result.Data.Interrupted || device.dataWrites != 16 || device.flushes != 8 {
		t.Fatalf("data=%+v dataWrites=%d flushes=%d", result.Data, device.dataWrites, device.flushes)
	}
	if !reflect.DeepEqual(device.events, expectedEvents()) {
		t.Fatalf("stage order mismatch; events=%v", device.events)
	}
}

func TestCommitRefusesEpochAndGenerationBeforeEffects(t *testing.T) {
	t.Run("invalid-request-epoch", func(t *testing.T) {
		device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 3, false)
		result, err := Commit(device, log, data, checkpoint, frontier, 0, 22, imageRequest(data, image))
		if !reflect.DeepEqual(result, Result{}) || err != storagewalreadycommit.ErrInvalidEpoch || len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("invalid epoch=(%+v,%v) effects=%v/%d", result, err, device.writes, device.flushes)
		}
	})
	t.Run("checkpoint-epoch", func(t *testing.T) {
		device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 3, false)
		result, err := Commit(device, log, data, checkpoint, frontier, 8, 22, imageRequest(data, image))
		if !reflect.DeepEqual(result, Result{}) || err != storagewalreadycommit.ErrCheckpointEpoch || len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("epoch mismatch=(%+v,%v) effects=%v/%d", result, err, device.writes, device.flushes)
		}
	})
	t.Run("generation-exhausted", func(t *testing.T) {
		device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 9_007_199_254_740_991, false)
		result, err := Commit(device, log, data, checkpoint, frontier, 7, 22, imageRequest(data, image))
		if !reflect.DeepEqual(result, Result{}) || err != storagewalfrontierbankpublication.ErrGenerationExhausted || len(device.writes) != 0 || device.flushes != 0 {
			t.Fatalf("generation exhaustion=(%+v,%v) effects=%v/%d", result, err, device.writes, device.flushes)
		}
	})
}

func TestCommitRefusesDirtySuffixBeforeAnyEffects(t *testing.T) {
	device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 3, true)
	result, err := Commit(device, log, data, checkpoint, frontier, 7, 22, imageRequest(data, image))
	var slot storagewalfrontierprefix.SlotError
	if !reflect.DeepEqual(result, Result{}) || !errors.As(err, &slot) || slot.Page != 3 || slot.Cause != storagewalfrontierappendadmission.ErrUnclearedSuffix || len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("dirty suffix=(%+v,%#v) effects=%v/%d", result, err, device.writes, device.flushes)
	}
}

func TestCommitPreservesPartialWALReceiptAndStops(t *testing.T) {
	device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 3, false)
	device.writeAt = 2
	result, err := Commit(device, log, data, checkpoint, frontier, 7, 22, imageRequest(data, image))
	if err != errWrite || result.Applied || result.Log.AcknowledgedRecords != 0 || result.Log.LastLSN != 4 || !result.Log.LastAppend.Attempted || result.Log.LastAppend.Page != 3 || result.Log.LastAppend.WrittenBlocks != 2 || result.Frontier != (storagewalfrontierbankpublication.Report{}) || result.Data != (storagewalredoapply.Receipt{}) {
		t.Fatalf("partial WAL=(%+v,%v)", result, err)
	}
	if device.dataWrites != 0 || device.flushes != 0 {
		t.Fatalf("later stage ran: data writes=%d flushes=%d", device.dataWrites, device.flushes)
	}
}

func TestCommitDoesNotApplyBeforeAllFrontierCopiesAcknowledge(t *testing.T) {
	device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 3, false)
	device.flushAt = 3
	result, err := Commit(device, log, data, checkpoint, frontier, 7, 22, imageRequest(data, image))
	if err != errFlush || result.Applied || !result.Log.LastAppend.Acknowledged || result.Log.AcknowledgedRecords != 3 || result.Frontier.ConfirmedCopies != 0 || !result.Frontier.Attempted || result.Frontier.LastSlot != 0 || result.Data != (storagewalredoapply.Receipt{}) {
		t.Fatalf("frontier refusal=(%+v,%v)", result, err)
	}
	if device.dataWrites != 0 {
		t.Fatalf("data applied before frontier acknowledgement: %d blocks", device.dataWrites)
	}
}

func TestCommitKeepsPublishedFrontierWhenDataReplayIsInterrupted(t *testing.T) {
	device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 3, false)
	device.writeAt = 72 + 24 + 4
	result, err := Commit(device, log, data, checkpoint, frontier, 7, 22, imageRequest(data, image))
	if err != errWrite || result.Applied || !result.Frontier.Published || result.Frontier.Proposed.LastCommitLSN != result.Log.LastLSN || !result.Data.Interrupted || result.Data.PageID != 0 || result.Data.RecordLSN != 5 || result.Data.WrittenBlocks != 4 {
		t.Fatalf("data replay refusal=(%+v,%v)", result, err)
	}
	if result.Log.AcknowledgedRecords != 3 || result.Frontier.ConfirmedCopies != 4 || device.dataWrites != 5 {
		t.Fatalf("receipts=%+v/%+v data writes=%d", result.Log, result.Frontier, device.dataWrites)
	}
}

func TestCommitValidatesRequestedImagesBeforeLogWrites(t *testing.T) {
	device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 3, false)
	bad := imageRequest(data, image)
	bad[0].Image = []byte{1}
	result, err := Commit(device, log, data, checkpoint, frontier, 7, 22, bad)
	if !reflect.DeepEqual(result.Log, storagewalpublishcommit.Result{}) || !errors.Is(err, storagewalredoplan.ErrImageWidth) {
		t.Fatalf("invalid images=(%+v,%v)", result, err)
	}
	if result.Before.Frontier.Record.LastCommitLSN != 3 || len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("invalid images produced effects or lost admission: result=%+v", result)
	}
}

func TestCommitCanPublishZeroImageTransaction(t *testing.T) {
	device, log, data, checkpoint, frontier, _ := makeDevice(t, 7, 3, false)
	result, err := Commit(device, log, data, checkpoint, frontier, 7, 22, nil)
	if err != nil || !result.Applied || result.Log.AcknowledgedRecords != 2 || result.Log.LastLSN != 5 || result.Frontier.Proposed.LastCommitLSN != 5 || result.Data != (storagewalredoapply.Receipt{}) || device.dataWrites != 0 {
		t.Fatalf("empty transaction=(%+v,%v)", result, err)
	}
}

func FuzzCommitStageReceipts(f *testing.F) {
	f.Add(uint8(0), uint8(0))
	f.Add(uint8(1), uint8(3))
	f.Add(uint8(2), uint8(4))
	f.Fuzz(func(t *testing.T, mode, index uint8) {
		device, log, data, checkpoint, frontier, image := makeDevice(t, 7, 3, false)
		if mode%3 == 0 {
			device.writeAt = int(index) % 113
		} else if mode%3 == 1 {
			device.flushAt = int(index) % 9
		}
		result, err := Commit(device, log, data, checkpoint, frontier, 7, 22, imageRequest(data, image))
		if result.Data != (storagewalredoapply.Receipt{}) && !result.Frontier.Published {
			t.Fatal("data was applied before bank publication")
		}
		if result.Applied != (err == nil) || result.Applied && (!result.Frontier.Published || result.Log.LastLSN != result.Frontier.Proposed.LastCommitLSN) {
			t.Fatalf("stage mismatch result=%+v err=%v", result, err)
		}
		if !result.Frontier.Published && result.Data != (storagewalredoapply.Receipt{}) {
			t.Fatalf("data receipt before frontier publication: %+v", result.Data)
		}
	})
}
