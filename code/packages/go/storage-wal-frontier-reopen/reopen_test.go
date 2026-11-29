package storagewalfrontierreopen

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalfrontierclear "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-clear"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
	storagewalredoplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan"
)

var errWrite = errors.New("scripted write refusal")
var errFlush = errors.New("scripted barrier refusal")

type testDevice struct {
	geometry blockdevicecontract.Geometry
	blocks   map[int64][]byte
	reads    []int64
	writes   []int64
	writeAt  int
	flushAt  int
	flushes  int
	events   []string
}

type crashDevice struct {
	geometry blockdevicecontract.Geometry
	durable  map[int64][]byte
	pending  map[int64][]byte
	dirty    []int64
	writeAt  int
	flushAt  int
	writes   int
	flushes  int
}

func (device *testDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }
func (device *testDevice) ReadBlock(block int64) ([]byte, error) {
	device.reads = append(device.reads, block)
	device.events = append(device.events, "R")
	return bytes.Clone(device.blocks[block]), nil
}
func (device *testDevice) WriteBlock(block int64, data []byte) error {
	index := len(device.writes)
	device.writes = append(device.writes, block)
	device.events = append(device.events, "W")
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

func (device *crashDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }
func (device *crashDevice) ReadBlock(block int64) ([]byte, error) {
	if value, ok := device.pending[block]; ok {
		return bytes.Clone(value), nil
	}
	return bytes.Clone(device.durable[block]), nil
}
func (device *crashDevice) WriteBlock(block int64, data []byte) error {
	index := device.writes
	device.writes++
	if index == device.writeAt {
		return errWrite
	}
	if _, dirty := device.pending[block]; !dirty {
		device.dirty = append(device.dirty, block)
	}
	device.pending[block] = bytes.Clone(data)
	return nil
}
func (device *crashDevice) Flush() error {
	index := device.flushes
	device.flushes++
	if index == device.flushAt {
		// A failed barrier may have made a byte-independent prefix durable.
		for _, block := range device.dirty[:len(device.dirty)/2] {
			device.durable[block] = bytes.Clone(device.pending[block])
		}
		return errFlush
	}
	for _, block := range device.dirty {
		device.durable[block] = bytes.Clone(device.pending[block])
	}
	device.pending = make(map[int64][]byte)
	device.dirty = nil
	return nil
}

func (device *crashDevice) restart() *crashDevice {
	copyBlocks := make(map[int64][]byte, len(device.durable))
	for block, value := range device.durable {
		copyBlocks[block] = bytes.Clone(value)
	}
	return &crashDevice{geometry: device.geometry, durable: copyBlocks, pending: make(map[int64][]byte), writeAt: -1, flushAt: -1}
}

func (device *crashDevice) durableSnapshot() map[int64][]byte {
	result := make(map[int64][]byte, len(device.durable))
	for block, value := range device.durable {
		result[block] = bytes.Clone(value)
	}
	return result
}

func testLayouts() (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	geometry := blockdevicecontract.Geometry{BlockCount: 256, BytesPerBlock: 8}
	return storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 8, BlocksPerPage: 24},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 192, PageCount: 1, BlocksPerPage: 16},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 208, PageCount: 2, BlocksPerPage: 5},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 218, PageCount: 4, BlocksPerPage: 6}
}

func putPage(device *testDevice, layout storagepagelayout.Layout, pageID int64, page []byte) {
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

func testCheckpointPage(t *testing.T, record storagewalcheckpointrecord.Record) []byte {
	t.Helper()
	page, err := storagewalcheckpointslot.Stage(record)
	if err != nil {
		t.Fatal(err)
	}
	page[storagewalcheckpointslot.GuardOffset] = 0
	return page
}

func makeDevice(t *testing.T, mismatch, malformed, corruptSuffix bool) (*testDevice, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, []byte) {
	t.Helper()
	log, data, checkpoint, frontier := testLayouts()
	device := &testDevice{geometry: log.Geometry, blocks: make(map[int64][]byte), writeAt: -1, flushAt: -1}
	for block := int64(0); block < log.Geometry.BlockCount; block++ {
		value := make([]byte, log.Geometry.BytesPerBlock)
		for index := range value {
			value[index] = byte((int(block)*23+index*17)%251 + 1)
		}
		device.blocks[block] = value
	}
	checkpoints := [2]storagewalcheckpointrecord.Record{
		{Phase: storagewalcheckpointrecord.Ready, Epoch: 6, PreviousLSN: 90},
		{Phase: storagewalcheckpointrecord.Ready, Epoch: 7, PreviousLSN: 9_007_199_254_740_991},
	}
	for slot, record := range checkpoints {
		putPage(device, checkpoint, int64(slot), testCheckpointPage(t, record))
	}
	old := storagewalfrontierrecord.Record{Epoch: 7, Generation: 2, LastCommitLSN: 2}
	current := storagewalfrontierrecord.Record{Epoch: 7, Generation: 3, LastCommitLSN: 3}
	frontiers := [4]storagewalfrontierrecord.Record{current, current, current, current}
	if mismatch {
		frontiers = [4]storagewalfrontierrecord.Record{old, old, current, current}
	}
	for slot, record := range frontiers {
		frame, err := storagewalfrontierrecord.Encode(record)
		if err != nil {
			t.Fatal(err)
		}
		putPage(device, frontier, int64(slot), frame)
	}
	image := make([]byte, int(data.BlocksPerPage*data.Geometry.BytesPerBlock))
	for index := range image {
		image[index] = byte(index*3 + 1)
	}
	records := []storagewalrecord.Record{
		{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 5},
		{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 5, PageID: 0, Image: image},
		{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 5},
	}
	if malformed {
		records[2].TxID = 9
	}
	for pageID, record := range records {
		page, err := storagewalpageslot.EncodePage(log.BlocksPerPage*log.Geometry.BytesPerBlock, record)
		if err != nil {
			t.Fatal(err)
		}
		putPage(device, log, int64(pageID), page)
	}
	if corruptSuffix {
		device.blocks[log.FirstBlock+3*log.BlocksPerPage][0] = 1
	}
	return device, log, data, checkpoint, frontier, image
}

func replaceFrontier(t *testing.T, device *testDevice, frontier storagepagelayout.Layout, record storagewalfrontierrecord.Record) {
	t.Helper()
	frame, err := storagewalfrontierrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	for slot := int64(0); slot < frontier.PageCount; slot++ {
		putPage(device, frontier, slot, frame)
	}
}

func pageBytes(device *testDevice, layout storagepagelayout.Layout, page int64) []byte {
	span, _ := layout.Span(page)
	result := make([]byte, int(span.BytesPerPage))
	for offset := int64(0); offset < span.BlockCount; offset++ {
		copy(result[int(offset*layout.Geometry.BytesPerBlock):], device.blocks[span.FirstBlock+offset])
	}
	return result
}

func TestReopenReadyRunsAdmissionRepairClearAndReplayInOrder(t *testing.T) {
	device, log, data, checkpoint, frontier, image := makeDevice(t, true, false, true)
	protectedBefore := make([][]byte, 3)
	for page := range protectedBefore {
		protectedBefore[page] = pageBytes(device, log, int64(page))
	}
	result, err := ReopenReady(device, log, data, checkpoint, frontier)
	if err != nil || !result.Ready {
		t.Fatalf("ReopenReady=(%+v,%v)", result, err)
	}
	if result.Snapshot.Checkpoint.Record.Epoch != 7 || result.Snapshot.Checkpoint.Record.PreviousLSN != 9_007_199_254_740_991 || result.Snapshot.Frontier.Record.LastCommitLSN != 3 || len(result.Snapshot.Writes) != 1 {
		t.Fatalf("snapshot=%+v", result.Snapshot)
	}
	if !result.Reconciled.Confirmed || result.Reconciled.ConfirmedRepairs != 2 || result.Reconciled.LastSlot != 1 || result.Reconciled.WrittenBlocks != frontier.BlocksPerPage {
		t.Fatalf("reconcile=%+v", result.Reconciled)
	}
	if result.Cleared != (storagewalfrontierclear.Receipt{FirstPage: 3, BlocksWritten: 5 * log.BlocksPerPage, Acknowledged: true}) {
		t.Fatalf("clear=%+v", result.Cleared)
	}
	if result.Replayed != (storagewalredoapply.Receipt{AcknowledgedWrites: 1}) {
		t.Fatalf("replay=%+v", result.Replayed)
	}
	if device.flushes != 4 || int64(len(device.writes)) != 2*frontier.BlocksPerPage+5*log.BlocksPerPage+data.BlocksPerPage {
		t.Fatalf("writes=%v flushes=%d", device.writes, device.flushes)
	}
	firstWrite := -1
	for index, event := range device.events {
		if event == "W" {
			firstWrite = index
			break
		}
	}
	if firstWrite < 0 || !reflect.DeepEqual(device.events[firstWrite:], expectedStageEvents(2*frontier.BlocksPerPage+5*log.BlocksPerPage+data.BlocksPerPage)) {
		t.Fatalf("post-admission event order=%v", device.events[firstWrite:])
	}
	for page, before := range protectedBefore {
		if !bytes.Equal(pageBytes(device, log, int64(page)), before) {
			t.Fatalf("protected WAL page %d changed", page)
		}
	}
	for page := int64(3); page < log.PageCount; page++ {
		if !bytes.Equal(pageBytes(device, log, page), make([]byte, log.BlocksPerPage*log.Geometry.BytesPerBlock)) {
			t.Fatalf("suffix page %d not zero", page)
		}
	}
	if !bytes.Equal(pageBytes(device, data, 0), image) {
		t.Fatal("data page does not contain captured image")
	}
	encoded, err := storagewalfrontierrecord.Encode(result.Snapshot.Frontier.Record)
	if err != nil {
		t.Fatal(err)
	}
	for slot := int64(0); slot < frontier.PageCount; slot++ {
		if !bytes.Equal(pageBytes(device, frontier, slot), encoded) {
			t.Fatalf("frontier slot %d was not reconciled", slot)
		}
	}
}

func expectedStageEvents(writes int64) []string {
	result := make([]string, 0, writes+4)
	for index := int64(0); index < 2*6; index++ {
		result = append(result, "W")
		if index == 5 || index == 11 {
			result = append(result, "F")
		}
	}
	for index := int64(0); index < 5*24; index++ {
		result = append(result, "W")
	}
	result = append(result, "F")
	for index := int64(0); index < 16; index++ {
		result = append(result, "W")
	}
	result = append(result, "F")
	return result
}

func TestReopenReadyRefusesMalformedProtectedPrefixBeforeAnyEffects(t *testing.T) {
	device, log, data, checkpoint, frontier, _ := makeDevice(t, true, true, true)
	result, err := ReopenReady(device, log, data, checkpoint, frontier)
	var positioned storagewalredoplan.RecordError
	if !reflect.DeepEqual(result, Result{}) || !errors.As(err, &positioned) || positioned.Index != 2 || positioned.Cause != storagewalredoplan.ErrTransactionInactive {
		t.Fatalf("malformed prefix=(%+v,%#v)", result, err)
	}
	if len(device.writes) != 0 || device.flushes != 0 {
		t.Fatalf("admission refusal effects=%v flushes=%d", device.writes, device.flushes)
	}
}

func TestReopenReadyStopsOnReconcileWriteRefusal(t *testing.T) {
	device, log, data, checkpoint, frontier, _ := makeDevice(t, true, false, false)
	device.writeAt = 2
	result, err := ReopenReady(device, log, data, checkpoint, frontier)
	if err != errWrite || result.Ready || result.Snapshot.Frontier.Record.LastCommitLSN != 3 || !result.Reconciled.Attempted || result.Reconciled.LastSlot != 0 || result.Reconciled.WrittenBlocks != 2 || result.Cleared != (storagewalfrontierclear.Receipt{}) || result.Replayed != (storagewalredoapply.Receipt{}) {
		t.Fatalf("repair write refusal=(%+v,%v)", result, err)
	}
}

func TestReopenReadyStopsWhenSuffixBarrierFails(t *testing.T) {
	device, log, data, checkpoint, frontier, _ := makeDevice(t, true, false, false)
	device.flushAt = 2
	result, err := ReopenReady(device, log, data, checkpoint, frontier)
	if err != errFlush || result.Ready || !result.Reconciled.Confirmed || result.Cleared != (storagewalfrontierclear.Receipt{FirstPage: 3, BlocksWritten: 5 * log.BlocksPerPage}) || result.Replayed != (storagewalredoapply.Receipt{}) {
		t.Fatalf("suffix failure=(%+v,%v)", result, err)
	}
}

func TestReopenReadyPreservesEarlierReceiptsOnApplyFailure(t *testing.T) {
	device, log, data, checkpoint, frontier, _ := makeDevice(t, true, false, false)
	device.writeAt = int(2*frontier.BlocksPerPage + 5*log.BlocksPerPage + 4)
	result, err := ReopenReady(device, log, data, checkpoint, frontier)
	wantReplay := storagewalredoapply.Receipt{Interrupted: true, PageID: 0, RecordLSN: 2, WrittenBlocks: 4}
	if err != errWrite || result.Ready || !result.Reconciled.Confirmed || !result.Cleared.Acknowledged || result.Replayed != wantReplay {
		t.Fatalf("apply failure=(%+v,%v)", result, err)
	}
}

func TestReopenReadyStopsAtEveryWriteAndBarrier(t *testing.T) {
	const repairBlocks = 2 * 6
	const clearBlocks = 5 * 24
	const dataBlocks = 16
	for failure := 0; failure < repairBlocks+clearBlocks+dataBlocks; failure++ {
		t.Run(fmt.Sprintf("write-%03d", failure), func(t *testing.T) {
			device, log, data, checkpoint, frontier, _ := makeDevice(t, true, false, false)
			device.writeAt = failure
			result, err := ReopenReady(device, log, data, checkpoint, frontier)
			if err != errWrite || result.Ready || len(device.writes) != failure+1 {
				t.Fatalf("failure %d result=%+v err=%v writes=%d", failure, result, err, len(device.writes))
			}
			switch {
			case failure < repairBlocks:
				wantSlot := int64(failure / 6)
				if !result.Reconciled.Attempted || result.Reconciled.LastSlot != wantSlot || result.Reconciled.WrittenBlocks != int64(failure%6) || result.Cleared != (storagewalfrontierclear.Receipt{}) || result.Replayed != (storagewalredoapply.Receipt{}) {
					t.Fatalf("repair failure %d receipts=%+v", failure, result)
				}
			case failure < repairBlocks+clearBlocks:
				if !result.Reconciled.Confirmed || result.Cleared.Acknowledged || result.Cleared.BlocksWritten != int64(failure-repairBlocks) || result.Replayed != (storagewalredoapply.Receipt{}) {
					t.Fatalf("clear failure %d receipts=%+v", failure, result)
				}
			default:
				if !result.Reconciled.Confirmed || !result.Cleared.Acknowledged || !result.Replayed.Interrupted || result.Replayed.WrittenBlocks != int64(failure-repairBlocks-clearBlocks) {
					t.Fatalf("replay failure %d receipts=%+v", failure, result)
				}
			}
		})
	}
	for failure := 0; failure < 4; failure++ {
		t.Run(fmt.Sprintf("barrier-%d", failure), func(t *testing.T) {
			device, log, data, checkpoint, frontier, _ := makeDevice(t, true, false, false)
			device.flushAt = failure
			result, err := ReopenReady(device, log, data, checkpoint, frontier)
			if err != errFlush || result.Ready || device.flushes != failure+1 {
				t.Fatalf("barrier failure %d result=%+v err=%v flushes=%d", failure, result, err, device.flushes)
			}
			switch failure {
			case 0:
				if result.Reconciled.Confirmed || result.Reconciled.ConfirmedRepairs != 0 || result.Cleared != (storagewalfrontierclear.Receipt{}) {
					t.Fatalf("first repair barrier receipts=%+v", result)
				}
			case 1:
				if result.Reconciled.Confirmed || result.Reconciled.ConfirmedRepairs != 1 || result.Reconciled.LastSlot != 1 || result.Cleared != (storagewalfrontierclear.Receipt{}) {
					t.Fatalf("second repair barrier receipts=%+v", result)
				}
			case 2:
				if !result.Reconciled.Confirmed || result.Cleared.Acknowledged || result.Cleared.BlocksWritten != clearBlocks || result.Replayed != (storagewalredoapply.Receipt{}) {
					t.Fatalf("clear barrier receipts=%+v", result)
				}
			case 3:
				if !result.Reconciled.Confirmed || !result.Cleared.Acknowledged || !result.Replayed.Interrupted || result.Replayed.WrittenBlocks != dataBlocks {
					t.Fatalf("redo barrier receipts=%+v", result)
				}
			}
		})
	}
}

func TestEveryStageCutRestartsToTheCleanDurableImage(t *testing.T) {
	seed, log, data, checkpoint, frontier, _ := makeDevice(t, true, false, true)
	newCrashDevice := func() *crashDevice {
		blocks := make(map[int64][]byte, len(seed.blocks))
		for block, value := range seed.blocks {
			blocks[block] = bytes.Clone(value)
		}
		return &crashDevice{geometry: seed.geometry, durable: blocks, pending: make(map[int64][]byte), writeAt: -1, flushAt: -1}
	}
	clean := newCrashDevice()
	if result, err := ReopenReady(clean, log, data, checkpoint, frontier); err != nil || !result.Ready {
		t.Fatalf("clean durable reopen=(%+v,%v)", result, err)
	}
	want := clean.durableSnapshot()
	for cut := 0; cut < 148; cut++ {
		t.Run(fmt.Sprintf("write-%03d", cut), func(t *testing.T) {
			device := newCrashDevice()
			device.writeAt = cut
			if _, err := ReopenReady(device, log, data, checkpoint, frontier); err != errWrite {
				t.Fatalf("cut at write %d returned %v", cut, err)
			}
			restarted := device.restart()
			result, err := ReopenReady(restarted, log, data, checkpoint, frontier)
			if err != nil || !result.Ready || !reflect.DeepEqual(restarted.durableSnapshot(), want) {
				t.Fatalf("retry after write %d=(%+v,%v), durable image mismatch", cut, result, err)
			}
		})
	}
	for cut := 0; cut < 4; cut++ {
		t.Run(fmt.Sprintf("barrier-%d", cut), func(t *testing.T) {
			device := newCrashDevice()
			device.flushAt = cut
			if _, err := ReopenReady(device, log, data, checkpoint, frontier); err != errFlush {
				t.Fatalf("cut at barrier %d returned %v", cut, err)
			}
			restarted := device.restart()
			result, err := ReopenReady(restarted, log, data, checkpoint, frontier)
			if err != nil || !result.Ready || !reflect.DeepEqual(restarted.durableSnapshot(), want) {
				t.Fatalf("retry after barrier %d=(%+v,%v), durable image mismatch", cut, result, err)
			}
		})
	}
}

func TestReopenReadyZeroRankClearsWholeReservation(t *testing.T) {
	device, log, data, checkpoint, frontier, _ := makeDevice(t, false, false, false)
	for page := int64(0); page < log.PageCount; page++ {
		putPage(device, log, page, make([]byte, int(log.BlocksPerPage*log.Geometry.BytesPerBlock)))
	}
	replaceFrontier(t, device, frontier, storagewalfrontierrecord.Record{Epoch: 7, Generation: 1})
	result, err := ReopenReady(device, log, data, checkpoint, frontier)
	if err != nil || !result.Ready {
		t.Fatalf("zero-rank ReopenReady=(%+v,%v)", result, err)
	}
	if result.Snapshot.Frontier.Record.LastCommitLSN != 0 || len(result.Snapshot.Writes) != 0 || result.Cleared != (storagewalfrontierclear.Receipt{FirstPage: 0, BlocksWritten: log.PageCount * log.BlocksPerPage, Acknowledged: true}) || result.Replayed != (storagewalredoapply.Receipt{}) {
		t.Fatalf("zero-rank result=%+v", result)
	}
	if len(device.writes) != int(log.PageCount*log.BlocksPerPage) || device.flushes != 1 {
		t.Fatalf("zero-rank effects writes=%d flushes=%d", len(device.writes), device.flushes)
	}
}

func TestReopenReadyFullReservationDoesNotClear(t *testing.T) {
	device, log, data, checkpoint, frontier, _ := makeDevice(t, false, false, false)
	for page := int64(0); page < log.PageCount; page++ {
		putPage(device, log, page, make([]byte, int(log.BlocksPerPage*log.Geometry.BytesPerBlock)))
	}
	var finalImage []byte
	for index := int64(0); index < log.PageCount; index++ {
		var record storagewalrecord.Record
		switch index {
		case 0:
			record = storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 11}
		case log.PageCount - 1:
			record = storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: uint64(index + 1), TxID: 11}
		default:
			image := bytes.Repeat([]byte{byte(index)}, int(data.BlocksPerPage*data.Geometry.BytesPerBlock))
			finalImage = image
			record = storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: uint64(index + 1), TxID: 11, PageID: 0, Image: image}
		}
		page, err := storagewalpageslot.EncodePage(log.BlocksPerPage*log.Geometry.BytesPerBlock, record)
		if err != nil {
			t.Fatal(err)
		}
		putPage(device, log, index, page)
	}
	replaceFrontier(t, device, frontier, storagewalfrontierrecord.Record{Epoch: 7, Generation: 2, LastCommitLSN: uint64(log.PageCount)})
	result, err := ReopenReady(device, log, data, checkpoint, frontier)
	if err != nil || !result.Ready {
		t.Fatalf("full-rank ReopenReady=(%+v,%v)", result, err)
	}
	if result.Snapshot.Frontier.Record.LastCommitLSN != uint64(log.PageCount) || result.Cleared != (storagewalfrontierclear.Receipt{FirstPage: log.PageCount, Acknowledged: true}) || result.Replayed.AcknowledgedWrites != int(log.PageCount-2) {
		t.Fatalf("full-rank result=%+v", result)
	}
	if len(device.writes) != int((log.PageCount-2)*data.BlocksPerPage) || device.flushes != int(log.PageCount-2) || !bytes.Equal(pageBytes(device, data, 0), finalImage) {
		t.Fatalf("full-rank effects writes=%d flushes=%d", len(device.writes), device.flushes)
	}
}

func FuzzReopenReadyStageReceipts(f *testing.F) {
	f.Add(uint8(0), uint8(0), uint8(0))
	f.Add(uint8(1), uint8(2), uint8(0))
	f.Add(uint8(2), uint8(0), uint8(2))
	f.Add(uint8(1), uint8(10), uint8(3))
	f.Fuzz(func(t *testing.T, mode, writeIndex, flushIndex uint8) {
		device, log, data, checkpoint, frontier, _ := makeDevice(t, true, false, true)
		switch mode % 3 {
		case 0:
			device.writeAt = int(writeIndex) % 149
		case 1:
			device.flushAt = int(flushIndex) % 5
		}
		result, err := ReopenReady(device, log, data, checkpoint, frontier)
		if err == nil {
			if !result.Ready || result.Reconciled.ConfirmedRepairs != 2 || !result.Cleared.Acknowledged || result.Replayed.AcknowledgedWrites != 1 {
				t.Fatalf("success receipt=%+v", result)
			}
			return
		}
		if result.Ready || result.Snapshot.Checkpoint.Record.Epoch != 7 {
			t.Fatalf("refusal state=%+v error=%v", result, err)
		}
		if result.Reconciled.ConfirmedRepairs > 2 || result.Cleared.BlocksWritten > 5*log.BlocksPerPage || result.Replayed.WrittenBlocks > data.BlocksPerPage {
			t.Fatalf("out-of-range receipts=%+v", result)
		}
		if !result.Cleared.Acknowledged && result.Replayed != (storagewalredoapply.Receipt{}) {
			t.Fatalf("replayed after failed clear: %+v", result)
		}
	})
}
