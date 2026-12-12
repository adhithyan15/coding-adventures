package storagewalwitnessreopen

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
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
	storagewalwitnesspage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page"
)

func witnessLayouts() (storagepagelayout.Layout, storagepagelayout.Layout, storagepagelayout.Layout) {
	geometry := blockdevicecontract.Geometry{BlockCount: 128, BytesPerBlock: 8}
	return storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 5, BlocksPerPage: 7},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 40, PageCount: 1, BlocksPerPage: 1},
		storagepagelayout.Layout{Geometry: geometry, FirstBlock: 48, PageCount: 2, BlocksPerPage: 5}
}

func makeRecordPage(t testing.TB, width int64, record storagewalrecord.Record) []byte {
	t.Helper()
	page, err := storagewalpageslot.EncodePage(width, record)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func makeWitnessPage(t testing.TB, width int64, witness storagewalcommitwitness.Witness) []byte {
	t.Helper()
	page, err := storagewalwitnesspage.EncodePage(width, witness)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func validCommittedWitnessPages(t testing.TB, width int64, payload []byte) [][]byte {
	t.Helper()
	return [][]byte{
		makeRecordPage(t, width, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 11}),
		makeRecordPage(t, width, storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 11, PageID: 0, Image: bytes.Clone(payload)}),
		makeRecordPage(t, width, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 11}),
		makeWitnessPage(t, width, storagewalcommitwitness.Witness{LSN: 4, TxID: 11, CommitLSN: 3}),
	}
}

func seedWitnessDevice(t *testing.T, device blockdevicecontract.Device, log, checkpoint storagepagelayout.Layout, pages [][]byte, checkpointRecord storagewalcheckpointrecord.Record) {
	t.Helper()
	pager, err := storagepageio.Open(device, log)
	if err != nil {
		t.Fatal(err)
	}
	for index := int64(0); index < log.PageCount; index++ {
		var page []byte
		if int(index) < len(pages) {
			page = pages[index]
		} else {
			page = make([]byte, log.BlocksPerPage*log.Geometry.BytesPerBlock)
		}
		if _, err := pager.WritePage(index, page); err != nil {
			t.Fatal(err)
		}
	}
	pager, err = storagepageio.Open(device, checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storagewalcheckpointslot.Stage(checkpointRecord)
	if err != nil {
		t.Fatal(err)
	}
	for ordinal := int64(0); ordinal < checkpoint.PageCount; ordinal++ {
		page := make([]byte, checkpoint.BlocksPerPage*checkpoint.Geometry.BytesPerBlock)
		if ordinal == 0 {
			copy(page, frame)
			page[storagewalcheckpointslot.GuardOffset] = 0
		}
		if _, err := pager.WritePage(ordinal, page); err != nil {
			t.Fatal(err)
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
}

func layoutPages(t *testing.T, device blockdevicecontract.Device, layout storagepagelayout.Layout) [][]byte {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	pages := make([][]byte, layout.PageCount)
	for index := range pages {
		pages[index], err = pager.ReadPage(int64(index))
		if err != nil {
			t.Fatal(err)
		}
	}
	return pages
}

func TestSameDamagedCommitNeedsItsImmediateWitness(t *testing.T) {
	log, data, checkpoint := witnessLayouts()
	payload := []byte{91, 82, 73, 64, 55, 46, 37, 28}
	good := validCommittedWitnessPages(t, log.BlocksPerPage*log.Geometry.BytesPerBlock, payload)
	bad := make([][]byte, len(good))
	for index := range good {
		bad[index] = bytes.Clone(good[index])
	}
	bad[2][4+12] ^= 0x20

	for _, tc := range []struct {
		name  string
		pages [][]byte
		valid bool
	}{
		{name: "surviving_witness", pages: bad, valid: true},
		{name: "same_damage_without_witness", pages: [][]byte{bad[0], bad[1], bad[2]}, valid: false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			device, err := memoryblockdevice.New(log.Geometry)
			if err != nil {
				t.Fatal(err)
			}
			ready := testRecord(storagewalcheckpointrecord.Ready, 9, 0)
			seedWitnessDevice(t, device, log, checkpoint, tc.pages, ready)
			beforeLog, beforeCheckpoint := layoutPages(t, device, log), layoutPages(t, device, checkpoint)
			result, err := Reopen(device, log, data, checkpoint)
			if tc.valid {
				if err != nil || result.Observed != ready || result.Ready != ready || !reflect.DeepEqual(result.Reconstructed, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 11}) {
					t.Fatalf("witnessed reopen=(%+v,%v)", result, err)
				}
				if result.Replay.LastLSN != 4 || result.Replay.Replay.AcknowledgedWrites != 1 || !bytes.Equal(readBlock(t, device, data.FirstBlock), payload) {
					t.Fatalf("witnessed replay=%+v data=%v", result.Replay, readBlock(t, device, data.FirstBlock))
				}
			} else {
				var damaged *storagewalappend.DamagedTailError
				if !errors.As(err, &damaged) || result.Observed != ready || result.Ready != (storagewalcheckpointrecord.Record{}) || !reflect.DeepEqual(result, Result{Observed: ready}) {
					t.Fatalf("unwitnessed damaged tail=(%+v,%v)", result, err)
				}
				if !bytes.Equal(readBlock(t, device, data.FirstBlock), make([]byte, 8)) {
					t.Fatal("unwitnessed damaged commit was replayed")
				}
			}
			if !reflect.DeepEqual(layoutPages(t, device, log), beforeLog) || !reflect.DeepEqual(layoutPages(t, device, checkpoint), beforeCheckpoint) {
				t.Fatal("Ready reopen modified the WAL or checkpoint reservation")
			}
		})
	}
}

func TestReplayRefusalKeepsExactReceiptAndCanReopenAfterRestart(t *testing.T) {
	log, data, checkpoint := witnessLayouts()
	payload := []byte{21, 32, 43, 54, 65, 76, 87, 98}
	pages := validCommittedWitnessPages(t, log.BlocksPerPage*log.Geometry.BytesPerBlock, payload)
	pages[2][4+12] ^= 0x20
	base, err := memoryblockdevice.New(log.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	ready := testRecord(storagewalcheckpointrecord.Ready, 12, 0)
	seedWitnessDevice(t, base, log, checkpoint, pages, ready)
	beforeLog, beforeCheckpoint := layoutPages(t, base, log), layoutPages(t, base, checkpoint)
	flushFailure := errors.New("simulated lost data barrier")
	first := &failFlushDevice{inner: base, failAt: 1, err: flushFailure}
	result, err := Reopen(first, log, data, checkpoint)
	if err != flushFailure || result.Observed != ready || result.Ready != (storagewalcheckpointrecord.Record{}) || result.Replay.LastLSN != 0 {
		t.Fatalf("first replay refusal=(%+v,%v)", result, err)
	}
	if !reflect.DeepEqual(layoutPages(t, base, log), beforeLog) || !reflect.DeepEqual(layoutPages(t, base, checkpoint), beforeCheckpoint) {
		t.Fatal("failed Ready replay changed log or checkpoint bytes")
	}
	if !reflect.DeepEqual(result.Reconstructed, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 11}) ||
		!result.Replay.Replay.Interrupted || result.Replay.Replay.AcknowledgedWrites != 0 || result.Replay.Replay.PageID != 0 || result.Replay.Replay.RecordLSN != 2 || result.Replay.Replay.WrittenBlocks != 1 {
		t.Fatalf("lost-barrier receipt=%+v", result)
	}

	device := restart(t, base)
	for attempt := 0; attempt < 2; attempt++ {
		result, err = Reopen(device, log, data, checkpoint)
		if err != nil || result.Ready != ready || result.Replay.LastLSN != 4 ||
			!reflect.DeepEqual(result.Reconstructed, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 11}) ||
			!bytes.Equal(readBlock(t, device, data.FirstBlock), payload) {
			t.Fatalf("reopen attempt %d=(%+v,%v)", attempt, result, err)
		}
		device = restart(t, device)
	}
}

func TestResettingMixedWitnessLogClearsWithoutReplay(t *testing.T) {
	log, data, checkpoint := witnessLayouts()
	device, err := memoryblockdevice.New(log.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	marker := []byte{99, 88, 77, 66, 55, 44, 33, 22}
	if err := device.WriteBlock(data.FirstBlock, marker); err != nil {
		t.Fatal(err)
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	pages := validCommittedWitnessPages(t, 56, []byte{1, 3, 5, 7, 9, 11, 13, 15})
	pages[2][4+12] ^= 0x20
	resetting := testRecord(storagewalcheckpointrecord.Resetting, 15, 3)
	seedWitnessDevice(t, device, log, checkpoint, pages, resetting)
	result, err := Reopen(device, log, data, checkpoint)
	wantReady := testRecord(storagewalcheckpointrecord.Ready, resetting.Epoch, resetting.PreviousLSN)
	if err != nil || result.Observed != resetting || result.Ready != wantReady || !reflect.DeepEqual(result.Replay, storagewalrecovery.Result{}) {
		t.Fatalf("Resetting mixed reopen=(%+v,%v)", result, err)
	}
	if !bytes.Equal(readBlock(t, device, data.FirstBlock), marker) {
		t.Fatal("Resetting continuation replayed or changed data")
	}
	for _, page := range layoutPages(t, device, log) {
		if !bytes.Equal(page, make([]byte, len(page))) {
			t.Fatal("Resetting did not clear every mixed WAL page")
		}
	}
	captured, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil || captured.Selection.Record != wantReady {
		t.Fatalf("Ready after mixed clear=(%+v,%v)", captured.Selection, err)
	}
}

func TestReadyAdmissionRefusalPreventsReplayOfValidPrefix(t *testing.T) {
	log, data, checkpoint := witnessLayouts()
	payload := []byte{9, 8, 7, 6, 5, 4, 3, 2}
	pages := [][]byte{
		makeRecordPage(t, 56, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 4}),
		makeRecordPage(t, 56, storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 4, PageID: 0, Image: payload}),
		makeRecordPage(t, 56, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 4}),
		append([]byte{1}, make([]byte, 55)...),
		makeRecordPage(t, 56, storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 4, TxID: 9}),
	}
	base, err := memoryblockdevice.New(log.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	ready := testRecord(storagewalcheckpointrecord.Ready, 7, 0)
	seedWitnessDevice(t, base, log, checkpoint, pages, ready)
	device := &countDevice{inner: base}
	result, err := Reopen(device, log, data, checkpoint)
	if err != storagewalscan.ErrPageAfterTail || result.Observed != ready || result.Ready != (storagewalcheckpointrecord.Record{}) {
		t.Fatalf("admission refusal=(%+v,%v)", result, err)
	}
	if device.writes != 0 || device.flushes != 0 || !bytes.Equal(readBlock(t, base, data.FirstBlock), make([]byte, 8)) {
		t.Fatalf("redo ran before complete admission: writes=%d flushes=%d data=%v", device.writes, device.flushes, readBlock(t, base, data.FirstBlock))
	}
}

func joinPages(pages [][]byte) []byte {
	var raw []byte
	for _, page := range pages {
		raw = append(raw, page...)
	}
	return raw
}

func FuzzReopenWitnessedCapturedPages(f *testing.F) {
	const width = 56
	payload := []byte{1, 2, 3, 4, 5, 6, 7, 8}
	good := validCommittedWitnessPages(f, width, payload)
	f.Add(joinPages(good))
	damaged := make([][]byte, len(good))
	for index := range good {
		damaged[index] = bytes.Clone(good[index])
	}
	damaged[2][4+12] ^= 0x20
	f.Add(joinPages(damaged))
	f.Add(joinPages(good[:3]))
	f.Add(bytes.Repeat([]byte{0}, width*5))
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > width*5 {
			t.Skip()
		}
		log, data, checkpoint := witnessLayouts()
		device, err := memoryblockdevice.New(log.Geometry)
		if err != nil {
			t.Fatal(err)
		}
		ready := testRecord(storagewalcheckpointrecord.Ready, 1, 0)
		seedWitnessDevice(t, device, log, checkpoint, nil, ready)
		pager, err := storagepageio.Open(device, log)
		if err != nil {
			t.Fatal(err)
		}
		for index := int64(0); index < log.PageCount; index++ {
			page := make([]byte, width)
			start := int(index) * width
			if start < len(raw) {
				copy(page, raw[start:min(start+width, len(raw))])
			}
			if _, err := pager.WritePage(index, page); err != nil {
				t.Fatal(err)
			}
		}
		if err := device.Flush(); err != nil {
			t.Fatal(err)
		}
		beforeLog, beforeCheckpoint := layoutPages(t, device, log), layoutPages(t, device, checkpoint)
		result, err := Reopen(device, log, data, checkpoint)
		if !reflect.DeepEqual(layoutPages(t, device, log), beforeLog) || !reflect.DeepEqual(layoutPages(t, device, checkpoint), beforeCheckpoint) {
			t.Fatal("reopen changed captured WAL or checkpoint bytes")
		}
		if err != nil {
			if result.Ready != (storagewalcheckpointrecord.Record{}) || result.Replay.LastLSN != 0 {
				t.Fatalf("refusal exposed a completed boundary: %+v (%v)", result, err)
			}
			return
		}
		if result.Ready != ready || result.Replay.LastLSN > uint64(log.PageCount) {
			t.Fatalf("successful boundary is inconsistent: %+v", result)
		}
	})
}
