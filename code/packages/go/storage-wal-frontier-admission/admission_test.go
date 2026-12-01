package storagewalfrontieradmission

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalfrontierbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierprefix "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan"
)

var errInjectedRead = errors.New("injected block read failure")

type testDevice struct {
	geometry   blockdevicecontract.Geometry
	blocks     map[int64][]byte
	reads      []int64
	readErrors map[int64]error
	shortBlock int64
	writes     int
	flushes    int
}

func (device *testDevice) Geometry() blockdevicecontract.Geometry { return device.geometry }
func (device *testDevice) ReadBlock(block int64) ([]byte, error) {
	device.reads = append(device.reads, block)
	if err := device.readErrors[block]; err != nil {
		return nil, err
	}
	value := bytes.Clone(device.blocks[block])
	if value == nil {
		value = make([]byte, int(device.geometry.BytesPerBlock))
	}
	if block == device.shortBlock {
		return value[:len(value)-1], nil
	}
	return value, nil
}
func (device *testDevice) WriteBlock(int64, []byte) error { device.writes++; return nil }
func (device *testDevice) Flush() error                   { device.flushes++; return nil }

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
		block := span.FirstBlock + offset
		device.blocks[block] = bytes.Clone(page[start : start+width])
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

func makeDevice(t *testing.T, checkpointRecords [2]storagewalcheckpointrecord.Record, frontierRecords [4]storagewalfrontierrecord.Record, records []storagewalrecord.Record) (*testDevice, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	t.Helper()
	log, data, checkpoint, frontier := testLayouts()
	device := &testDevice{geometry: log.Geometry, blocks: make(map[int64][]byte), readErrors: make(map[int64]error), shortBlock: -1}
	for pageID, record := range checkpointRecords {
		putPage(device, checkpoint, int64(pageID), testCheckpointPage(t, record))
	}
	for pageID, record := range frontierRecords {
		frame, err := storagewalfrontierrecord.Encode(record)
		if err != nil {
			t.Fatal(err)
		}
		putPage(device, frontier, int64(pageID), frame)
	}
	for pageID, record := range records {
		page, err := storagewalpageslot.EncodePage(log.BlocksPerPage*log.Geometry.BytesPerBlock, record)
		if err != nil {
			t.Fatal(err)
		}
		putPage(device, log, int64(pageID), page)
	}
	return device, log, data, checkpoint, frontier
}

func checkpointPair(epoch, previous uint64, phase storagewalcheckpointrecord.Phase) [2]storagewalcheckpointrecord.Record {
	return [2]storagewalcheckpointrecord.Record{
		{Phase: storagewalcheckpointrecord.Ready, Epoch: epoch - 1, PreviousLSN: 0},
		{Phase: phase, Epoch: epoch, PreviousLSN: previous},
	}
}

func frontierPair(epoch, rank uint64) [4]storagewalfrontierrecord.Record {
	older := storagewalfrontierrecord.Record{Epoch: epoch, Generation: 2, LastCommitLSN: 2}
	newer := storagewalfrontierrecord.Record{Epoch: epoch, Generation: 3, LastCommitLSN: rank}
	if rank == 2 {
		return [4]storagewalfrontierrecord.Record{older, older, older, older}
	}
	if rank == 0 {
		older = storagewalfrontierrecord.Record{Epoch: epoch, Generation: 1, LastCommitLSN: 0}
		newer = older
	}
	return [4]storagewalfrontierrecord.Record{older, older, newer, newer}
}

func goodRecords() []storagewalrecord.Record {
	image := make([]byte, 128)
	for i := range image {
		image[i] = byte(i ^ 0x5a)
	}
	return []storagewalrecord.Record{
		{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 7},
		{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 7, PageID: 0, Image: image},
		{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 7},
	}
}

func expectedReads(checkpoint, frontier, log storagepagelayout.Layout, rank uint64) []int64 {
	var result []int64
	for page := int64(0); page < checkpoint.PageCount; page++ {
		span, _ := checkpoint.Span(page)
		for offset := int64(0); offset < span.BlockCount; offset++ {
			result = append(result, span.FirstBlock+offset)
		}
	}
	for page := int64(0); page < frontier.PageCount; page++ {
		span, _ := frontier.Span(page)
		for offset := int64(0); offset < span.BlockCount; offset++ {
			result = append(result, span.FirstBlock+offset)
		}
	}
	for page := int64(0); page < int64(rank); page++ {
		span, _ := log.Span(page)
		for offset := int64(0); offset < span.BlockCount; offset++ {
			result = append(result, span.FirstBlock+offset)
		}
	}
	return result
}

func TestCaptureOrdersReadsAndPlansSelectedEpochPrefix(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, checkpointPair(7, 100, storagewalcheckpointrecord.Ready), frontierPair(7, 3), goodRecords())
	// The suffix is malformed but outside the frontier's exact protected rank.
	for offset := int64(0); offset < log.BlocksPerPage; offset++ {
		device.blocks[log.FirstBlock+3*log.BlocksPerPage+offset] = make([]byte, int(log.Geometry.BytesPerBlock))
	}
	device.blocks[log.FirstBlock+3*log.BlocksPerPage][0] = 1
	got, err := Capture(device, log, data, checkpoint, frontier)
	if err != nil {
		t.Fatal(err)
	}
	if got.Checkpoint != (storagewalcheckpointselection.Selection{Slot: 1, Record: storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 7, PreviousLSN: 100}}) {
		t.Fatalf("checkpoint selection=%+v", got.Checkpoint)
	}
	if got.Frontier != (storagewalfrontierbankselection.Selection{Record: frontierPair(7, 3)[2], Bank: 1, Matching: [4]bool{false, false, true, true}}) {
		t.Fatalf("frontier selection=%+v", got.Frontier)
	}
	if len(got.Writes) != 1 || got.Writes[0].Record.PageID != 0 || got.Writes[0].CommitLSN != 3 || !bytes.Equal(got.Writes[0].Record.Image, goodRecords()[1].Image) {
		t.Fatalf("redo writes=%+v", got.Writes)
	}
	if !reflect.DeepEqual(device.reads, expectedReads(checkpoint, frontier, log, 3)) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("reads=%v writes=%d flushes=%d", device.reads, device.writes, device.flushes)
	}
	physicalBefore := make([][]byte, log.BlocksPerPage)
	for offset := int64(0); offset < log.BlocksPerPage; offset++ {
		physicalBefore[offset] = bytes.Clone(device.blocks[log.FirstBlock+log.BlocksPerPage+offset])
	}
	got.Writes[0].Record.Image[0] ^= 0xff
	for offset := int64(0); offset < log.BlocksPerPage; offset++ {
		if !bytes.Equal(device.blocks[log.FirstBlock+log.BlocksPerPage+offset], physicalBefore[offset]) {
			t.Fatal("returned redo image aliases durable WAL page")
		}
	}
}

func TestCaptureZeroRankIgnoresPreviousEpochLSN(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, checkpointPair(9, 9_007_199_254_740_991, storagewalcheckpointrecord.Ready), frontierPair(9, 0), nil)
	got, err := Capture(device, log, data, checkpoint, frontier)
	if err != nil || got.Checkpoint.Record.Epoch != 9 || got.Frontier.Record != (storagewalfrontierrecord.Record{Epoch: 9, Generation: 1}) || got.Writes != nil {
		t.Fatalf("zero baseline=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(device.reads, expectedReads(checkpoint, frontier, log, 0)) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("zero baseline reads=%v effects=%d/%d", device.reads, device.writes, device.flushes)
	}
}

func TestCaptureResettingStopsBeforeFrontierReads(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, checkpointPair(7, 3, storagewalcheckpointrecord.Resetting), frontierPair(7, 3), goodRecords())
	got, err := Capture(device, log, data, checkpoint, frontier)
	if !isZeroSnapshot(got) || err != storagewalreadycommit.ErrCheckpointResetting {
		t.Fatalf("resetting=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(device.reads, expectedReads(checkpoint, frontier, log, 0)[:checkpoint.PageCount*checkpoint.BlocksPerPage]) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("resetting reads=%v effects=%d/%d", device.reads, device.writes, device.flushes)
	}
}

func TestCaptureStopsAtEveryReadFailure(t *testing.T) {
	_, log, data, checkpoint, frontier := makeDevice(t, checkpointPair(7, 100, storagewalcheckpointrecord.Ready), frontierPair(7, 3), goodRecords())
	order := expectedReads(checkpoint, frontier, log, 3)
	for index, block := range order {
		device, _, _, _, _ := makeDevice(t, checkpointPair(7, 100, storagewalcheckpointrecord.Ready), frontierPair(7, 3), goodRecords())
		device.readErrors[block] = errInjectedRead
		got, err := Capture(device, log, data, checkpoint, frontier)
		if !isZeroSnapshot(got) || !reflect.DeepEqual(device.reads, order[:index+1]) || device.writes != 0 || device.flushes != 0 {
			t.Fatalf("read failure %d got=(%+v,%v) reads=%v", index, got, err, device.reads)
		}
		prefixStart := int(checkpoint.PageCount*checkpoint.BlocksPerPage + frontier.PageCount*frontier.BlocksPerPage)
		if index < prefixStart {
			if err != errInjectedRead {
				t.Fatalf("direct read error %d=%v", index, err)
			}
		} else {
			var slot storagewalfrontierprefix.SlotError
			if !errors.As(err, &slot) || slot.Page != int64((index-prefixStart)/int(log.BlocksPerPage)) || slot.Cause != errInjectedRead {
				t.Fatalf("prefix read error %d=%#v", index, err)
			}
		}
	}
}

func TestCaptureStopsAtRepresentativeShortBlockWidths(t *testing.T) {
	_, log, data, checkpoint, frontier := makeDevice(t, checkpointPair(7, 100, storagewalcheckpointrecord.Ready), frontierPair(7, 3), goodRecords())
	order := expectedReads(checkpoint, frontier, log, 3)
	for _, index := range []int{0, int(checkpoint.PageCount * checkpoint.BlocksPerPage), int(checkpoint.PageCount*checkpoint.BlocksPerPage + frontier.PageCount*frontier.BlocksPerPage), len(order) - 1} {
		device, _, _, _, _ := makeDevice(t, checkpointPair(7, 100, storagewalcheckpointrecord.Ready), frontierPair(7, 3), goodRecords())
		device.shortBlock = order[index]
		got, err := Capture(device, log, data, checkpoint, frontier)
		if !isZeroSnapshot(got) || !reflect.DeepEqual(device.reads, order[:index+1]) {
			t.Fatalf("short block %d got=(%+v,%v) reads=%v", index, got, err, device.reads)
		}
		prefixStart := int(checkpoint.PageCount*checkpoint.BlocksPerPage + frontier.PageCount*frontier.BlocksPerPage)
		if index < prefixStart {
			if err != storagepageio.ErrBlockWidthMismatch {
				t.Fatalf("direct short error %d=%v", index, err)
			}
		} else {
			var slot storagewalfrontierprefix.SlotError
			if !errors.As(err, &slot) || slot.Cause != storagepageio.ErrBlockWidthMismatch {
				t.Fatalf("prefix short error %d=%#v", index, err)
			}
		}
	}
}

func TestCaptureRejectsMalformedTransactionWithPosition(t *testing.T) {
	records := []storagewalrecord.Record{
		{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 1},
		{Kind: storagewalrecord.CommitTransaction, LSN: 2, TxID: 2},
		{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 1},
	}
	device, log, data, checkpoint, frontier := makeDevice(t, checkpointPair(7, 999, storagewalcheckpointrecord.Ready), frontierPair(7, 3), records)
	got, err := Capture(device, log, data, checkpoint, frontier)
	var recordError storagewalredoplan.RecordError
	if !isZeroSnapshot(got) || !errors.As(err, &recordError) || recordError.Index != 1 || recordError.Cause != storagewalredoplan.ErrTransactionInactive || !errors.Is(err, storagewalredoplan.ErrTransactionInactive) {
		t.Fatalf("malformed transaction=(%+v,%#v)", got, err)
	}
	if !reflect.DeepEqual(device.reads, expectedReads(checkpoint, frontier, log, 3)) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("malformed trace=%v effects=%d/%d", device.reads, device.writes, device.flushes)
	}
}

func TestCaptureLayoutValidationPrecedesAllReads(t *testing.T) {
	device, log, data, checkpoint, frontier := makeDevice(t, checkpointPair(7, 1, storagewalcheckpointrecord.Ready), frontierPair(7, 3), goodRecords())
	frontier.PageCount = 3
	got, err := Capture(device, log, data, checkpoint, frontier)
	if !isZeroSnapshot(got) || err != storagewalfrontiercapture.ErrFrontierShape || len(device.reads) != 0 {
		t.Fatalf("layout=(%+v,%v), reads=%v", got, err, device.reads)
	}
}

func FuzzCaptureFrontierAdmission(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte{0, 1, 2})
	f.Add([]byte{0, 0, 1, 2})
	f.Add([]byte{0, 1, 1, 2, 2, 0})
	f.Add([]byte{1, 0, 2, 0, 1, 2, 0, 2})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 8 {
			t.Skip()
		}
		if len(input) == 1 {
			input = append(append([]byte(nil), input[0]), 2)
		}
		if len(input) == 0 {
			device, log, data, checkpoint, frontier := makeDevice(t, checkpointPair(7, 500, storagewalcheckpointrecord.Ready), frontierPair(7, 0), nil)
			got, err := Capture(device, log, data, checkpoint, frontier)
			if err != nil || got.Writes != nil || got.Checkpoint.Record.PreviousLSN != 500 {
				t.Fatalf("baseline=(%+v,%v)", got, err)
			}
			return
		}
		records := make([]storagewalrecord.Record, len(input))
		for index, value := range input {
			lsn := uint64(index + 1)
			txID := uint64((value>>4)%3 + 1)
			switch value % 3 {
			case 0:
				records[index] = storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: lsn, TxID: txID}
			case 1:
				imageLength := 128
				if value&4 != 0 {
					imageLength = 127
				}
				image := bytes.Repeat([]byte{value}, imageLength)
				records[index] = storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: lsn, TxID: txID, PageID: int64((value >> 3) % 2), Image: image}
			case 2:
				records[index] = storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: lsn, TxID: txID}
			}
		}
		records[len(records)-1] = storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: uint64(len(records)), TxID: records[len(records)-1].TxID}
		frameRank := uint64(len(records))
		frontiers := frontierPair(7, frameRank)
		device, log, data, checkpoint, frontier := makeDevice(t, checkpointPair(7, 900, storagewalcheckpointrecord.Ready), frontiers, records)
		got, err := Capture(device, log, data, checkpoint, frontier)
		want, wantErr, wantIndex := modelPlan(data, records)
		if wantErr != nil {
			var position storagewalredoplan.RecordError
			if !isZeroSnapshot(got) || !errors.As(err, &position) || position.Index != wantIndex || position.Cause != wantErr {
				t.Fatalf("history=%v got=(%+v,%#v) want cause=%v at %d", input, got, err, wantErr, wantIndex)
			}
			return
		}
		if err != nil || !equalWrites(got.Writes, want) {
			t.Fatalf("history=%v got=(%+v,%v) want=%+v", input, got, err, want)
		}
	})
}

func modelPlan(layout storagepagelayout.Layout, records []storagewalrecord.Record) ([]storagewalredoplan.RedoWrite, error, int) {
	type txState struct {
		active bool
		writes []storagewalrecord.Record
	}
	states := make(map[uint64]txState)
	var output []storagewalredoplan.RedoWrite
	for index, record := range records {
		switch record.Kind {
		case storagewalrecord.BeginTransaction:
			if _, ok := states[record.TxID]; ok {
				return nil, storagewalredoplan.ErrTransactionExists, index
			}
			states[record.TxID] = txState{active: true}
		case storagewalrecord.WritePageImage:
			state, ok := states[record.TxID]
			if !ok || !state.active {
				return nil, storagewalredoplan.ErrTransactionInactive, index
			}
			if _, err := layout.Span(record.PageID); err != nil {
				return nil, err, index
			}
			span, _ := layout.Span(record.PageID)
			if len(record.Image) != int(span.BytesPerPage) {
				return nil, storagewalredoplan.ErrImageWidth, index
			}
			state.writes = append(state.writes, record)
			states[record.TxID] = state
		case storagewalrecord.CommitTransaction:
			state, ok := states[record.TxID]
			if !ok || !state.active {
				return nil, storagewalredoplan.ErrTransactionInactive, index
			}
			state.active = false
			for _, write := range state.writes {
				owned := write
				owned.Image = bytes.Clone(write.Image)
				output = append(output, storagewalredoplan.RedoWrite{Record: owned, CommitLSN: record.LSN})
			}
			states[record.TxID] = state
		default:
			return nil, storagewalredoplan.ErrRecordKind, index
		}
	}
	return output, nil, -1
}

func equalWrites(left, right []storagewalredoplan.RedoWrite) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index].CommitLSN != right[index].CommitLSN || left[index].Record.Kind != right[index].Record.Kind || left[index].Record.LSN != right[index].Record.LSN || left[index].Record.TxID != right[index].Record.TxID || left[index].Record.PageID != right[index].Record.PageID || !bytes.Equal(left[index].Record.Image, right[index].Record.Image) {
			return false
		}
	}
	return true
}

func isZeroSnapshot(snapshot Snapshot) bool {
	return snapshot.Checkpoint == (storagewalcheckpointselection.Selection{}) && snapshot.Frontier == (storagewalfrontierbankselection.Selection{}) && snapshot.Writes == nil
}
